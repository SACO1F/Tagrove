//! Explicit chunk plans, bounded requests and durable per-batch checkpoints.
use crate::{
    anchors::{self, Anchor},
    db::Store,
    embedding_store as vectors,
    model::*,
    semantic::{Config, Sample, Work, CACHE_BUDGET, MAX_DIM, MAX_FILES},
};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
pub const MAX_PROJECTION_CHUNKS: usize = 20_000;
pub fn projection(c: &Config) -> String {
    format!("chunks-v1/{}", c.max_input_characters)
}
pub fn staged_vector(s: &Store, w: &Work, c: &Config, text: &str) -> Result<Option<Vec<f32>>> {
    let row:Option<(Vec<u8>,usize)>=s.conn.query_row("SELECT vector,dimension FROM semantic.staged WHERE file_id=? AND stamp=? AND model_key=? AND chunk_hash=?",params![w.id,w.stamp,c.stamp(),vectors::hash(text)],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(sql_err)?;
    Ok(row.and_then(|(v, d)| vectors::decode(&v, d).ok()))
}
pub fn attach(s: &Store) -> Result<()> {
    s.conn.execute_batch("CREATE TABLE IF NOT EXISTS semantic.coverage(file_id TEXT NOT NULL,model_key TEXT NOT NULL,stamp TEXT NOT NULL,projection TEXT NOT NULL,expected INTEGER NOT NULL,state TEXT NOT NULL,generation INTEGER NOT NULL,PRIMARY KEY(file_id,model_key));
        CREATE TABLE IF NOT EXISTS semantic.runs(generation INTEGER PRIMARY KEY,model_key TEXT NOT NULL,plan TEXT NOT NULL,state TEXT NOT NULL,requests INTEGER NOT NULL DEFAULT 0,characters INTEGER NOT NULL DEFAULT 0,bytes INTEGER NOT NULL DEFAULT 0,inputs INTEGER NOT NULL DEFAULT 0,checkpoints INTEGER NOT NULL DEFAULT 0,error TEXT NOT NULL DEFAULT '');
        CREATE TABLE IF NOT EXISTS semantic.staged(file_id TEXT NOT NULL,stamp TEXT NOT NULL,model_key TEXT NOT NULL,chunk_hash TEXT NOT NULL,vector BLOB NOT NULL,dimension INTEGER NOT NULL,PRIMARY KEY(file_id,stamp,model_key,chunk_hash));
        CREATE TABLE IF NOT EXISTS semantic.run_files(generation INTEGER NOT NULL,file_id TEXT NOT NULL,revision TEXT NOT NULL,identity TEXT NOT NULL,body_hash TEXT NOT NULL,stamp TEXT NOT NULL,expected INTEGER NOT NULL,completed INTEGER NOT NULL,state TEXT NOT NULL,PRIMARY KEY(generation,file_id));
        UPDATE semantic.runs SET state='interrupted' WHERE state='running';").map_err(sql_err)
}
fn works(s: &Store, c: &Config, ids: Option<&[String]>) -> Result<(Vec<Work>, Value)> {
    if !s.search_enabled()? {
        return Err(err("INDEX_DISABLED", "请先启用正文索引"));
    }
    if ids.is_some_and(|v| v.is_empty() || v.len() > MAX_FILES) {
        return Err(err("INVALID_INPUT", "文件选择范围无效"));
    }
    let eligible:i64=s.conn.query_row("SELECT count(*) FROM files f JOIN search.docs d ON d.id=f.id WHERE f.removed_at IS NULL AND f.status='available' AND d.state='done' AND d.parser=3 AND d.revision=f.revision AND d.identity=f.identity AND d.path=f.path",[],|r|r.get(0)).map_err(sql_err)?;
    let predicate = ids
        .map(|v| format!(" AND f.id IN ({})", vec!["?"; v.len()].join(",")))
        .unwrap_or_default();
    let mut st=s.conn.prepare(&format!("SELECT f.id FROM files f JOIN search.docs d ON d.id=f.id WHERE f.removed_at IS NULL AND f.status='available' AND d.state='done' AND d.parser=3 AND d.revision=f.revision AND d.identity=f.identity AND d.path=f.path{predicate} ORDER BY f.added DESC,f.id LIMIT {}",MAX_FILES+1)).map_err(sql_err)?;
    let files = st
        .query_map(rusqlite::params_from_iter(ids.into_iter().flatten()), |r| {
            r.get::<_, String>(0)
        })
        .map_err(sql_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    let mut out = vec![];
    let mut projected = 0;
    let mut omitted = 0;
    let mut empty = 0;
    for id in files.iter().take(MAX_FILES) {
        if projected >= MAX_PROJECTION_CHUNKS {
            omitted += 1;
            continue;
        }
        let file = s.file_metadata(id)?;
        let document = s.anchor_document(&file)?;
        let body_len = document.body.chars().count();
        let units: HashMap<_, _> = document
            .locations
            .iter()
            .map(|l| Ok((anchors::legacy_range(l, body_len)?, l.clone())))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .map(|(r, v)| ((r.start, r.end), v))
            .collect();
        let chunks = crate::content_chunks::split(&document)?;
        let mut samples = vec![];
        for chunk in chunks {
            let anchor: Anchor =
                serde_json::from_str(&chunk.anchor).map_err(|e| err("INDEX_INVALID", e))?;
            let location = units
                .get(&(anchor.unit_range.start, anchor.unit_range.end))
                .cloned()
                .unwrap_or(Value::Null);
            let chars: Vec<char> = chunk.body.chars().collect();
            for offset in (0..chars.len()).step_by(c.max_input_characters) {
                let text: String = chars
                    [offset..(offset + c.max_input_characters).min(chars.len())]
                    .iter()
                    .collect();
                if !text.trim().is_empty() {
                    samples.push(Sample {
                        start: anchor.range.start + offset,
                        text,
                        location: location.clone(),
                    });
                }
            }
        }
        if samples.is_empty() {
            empty += 1;
            continue;
        }
        if projected + samples.len() > MAX_PROJECTION_CHUNKS {
            omitted += 1;
            continue;
        }
        projected += samples.len();
        let stamp = s
            .semantic_stamp_for(id)?
            .ok_or_else(|| err("SEMANTIC_STALE", "正文修订已变化"))?;
        out.push(Work {
            id: id.clone(),
            name: file.name,
            revision: file.revision,
            identity: file.identity,
            body_hash: document.source.body_hash,
            stamp,
            samples,
            reuse: None,
            cached_vectors: vec![],
            force: false,
            resume: false,
            allowed_inputs: None,
        });
    }
    Ok((
        out,
        json!({"eligibleFiles":eligible,"selectedFiles":ids.map(|v|v.len()),"consideredFiles":files.len().min(MAX_FILES),"selectionWindowLimited":files.len()>MAX_FILES,"projectionDeferredFiles":omitted,"emptyFiles":empty,"projectedChunks":projected,"projectionChunkLimit":MAX_PROJECTION_CHUNKS,"extractionReadLimit":crate::search::READ_LIMIT,"extractionTextBudget":64*1024*1024}),
    ))
}
pub fn plan(s: &Store, ids: Option<&[String]>, mode: &str) -> Result<(Value, Vec<Work>, Config)> {
    if !["missing", "update", "rebuild"].contains(&mode) {
        return Err(err("INVALID_INPUT", "语义处理方式无效"));
    }
    let c = s.semantic_config()?;
    if !c.enabled {
        return Err(err("SEMANTIC_DISABLED", "请先配置并启用语义检索"));
    }
    let (all, mut coverage) = works(s, &c, ids)?;
    let mut todo = vec![];
    let mut cached = 0;
    let (mut requests, mut characters, mut bytes, mut scheduled_chunks, mut added_bytes) =
        (0usize, 0usize, 0usize, 0usize, 0i64);
    let used = vectors::payload_bytes(&s.conn)?;
    let dimension: Option<usize> = s
        .conn
        .query_row(
            "SELECT dimension FROM semantic.spaces WHERE profile_key=?",
            [c.stamp()],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    let dimension = dimension.unwrap_or(MAX_DIM);
    let mut planned = HashSet::new();
    let mut reasons = HashSet::new();
    let mut reused_samples = 0;
    for mut w in all {
        w.resume=mode!="rebuild" && s.conn.query_row("SELECT count(*)>0 FROM semantic.staged WHERE file_id=? AND stamp=? AND model_key=?",params![w.id,w.stamp,c.stamp()],|r|r.get(0)).map_err(sql_err)?;
        w.force = mode == "rebuild" || w.resume;
        s.semantic_prepare_reuse(&mut w, &c)?;
        let complete:bool=s.conn.query_row("SELECT count(*)>0 FROM semantic.coverage WHERE file_id=? AND model_key=? AND stamp=? AND projection=? AND expected=? AND state='complete'",params![w.id,c.stamp(),w.stamp,projection(&c),w.samples.len() as i64],|r|r.get(0)).map_err(sql_err)?;
        if !w.force && complete && w.reuse.is_some() {
            cached += 1;
            continue;
        }
        let binding_bytes = 8192
            + w.samples
                .iter()
                .map(|p| {
                    (p.text.len()
                        + p.location.to_string().len()
                        + w.id.len()
                        + w.stamp.len()
                        + c.stamp().len()
                        + 160) as i64
                })
                .sum::<i64>();
        if used + added_bytes + binding_bytes > CACHE_BUDGET {
            reasons.insert("cacheBytes");
            continue;
        }
        added_bytes += binding_bytes;
        let mut inputs = vec![];
        let mut chunk_hashes = HashSet::new();
        for (sample, vector) in w.samples.iter().zip(&w.cached_vectors) {
            if vector.is_some() {
                reused_samples += 1;
                continue;
            }
            let h = vectors::hash(&sample.text);
            if !chunk_hashes.insert(h.clone()) {
                continue;
            }
            if !w.force && planned.contains(&h) {
                continue;
            }
            if scheduled_chunks >= c.max_task_chunks {
                reasons.insert("chunks");
                continue;
            }
            if characters + sample.text.chars().count() > c.max_task_characters {
                reasons.insert("characters");
                continue;
            }
            let next_requests = (inputs.len() + 1).div_ceil(c.batch_size);
            if requests + next_requests > c.max_requests {
                reasons.insert("requests");
                continue;
            }
            let vector_bytes = (dimension * if w.force { 8 } else { 4 } + 512) as i64;
            if used + added_bytes + vector_bytes > CACHE_BUDGET {
                reasons.insert("cacheBytes");
                continue;
            }
            added_bytes += vector_bytes;
            scheduled_chunks += 1;
            characters += sample.text.chars().count();
            bytes += sample.text.len();
            inputs.push(sample.text.clone());
            planned.insert(h);
        }
        requests += inputs.len().div_ceil(c.batch_size);
        // All text already planned for a previous file is resolved from its
        // durable checkpoint before this work starts. Never expand this list.
        w.allowed_inputs = Some(inputs);
        todo.push(w);
    }
    let pending = todo.len();
    let mut reasons: Vec<_> = reasons.into_iter().collect();
    reasons.sort();
    coverage["fullFiles"] = json!(cached);
    coverage["pendingFiles"] = json!(pending);
    coverage["budgetReasons"] = json!(reasons);
    coverage["partial"] = json!(
        !reasons.is_empty()
            || coverage["selectionWindowLimited"] == true
            || coverage["projectionDeferredFiles"].as_u64().unwrap_or(0) > 0
    );
    let info = json!({"libraryFingerprint":vectors::hash(&s.root.to_string_lossy()),"files":todo.iter().map(|w|json!({"id":w.id,"name":w.name,"revision":w.revision,"identity":w.identity,"bodyHash":w.body_hash,"stamp":w.stamp,"sampleFingerprint":vectors::hash(&json!(w.samples).to_string()),"characters":w.allowed_inputs.as_ref().unwrap().iter().map(|v|v.chars().count()).sum::<usize>(),"samples":w.samples.len(),"scheduledSamples":w.allowed_inputs.as_ref().unwrap().len(),"resumingRebuild":w.resume})).collect::<Vec<_>>(),"mode":mode,"cached":cached,"pending":pending,"requests":requests,"reuse":todo.iter().filter(|w|w.reuse.is_some()).count(),"total":todo.len(),"model":c.model,"endpoint":c.endpoint,"modelKey":c.stamp(),"selection":ids,"reusedSamples":reused_samples,"uniquePendingSamples":planned.len(),"requestEstimate":"upperBound","storageFormat":vectors::FORMAT,"coverage":coverage,"budget":{"batchSize":c.batch_size,"maxInputCharacters":c.max_input_characters,"maxTaskCharacters":c.max_task_characters,"maxTaskChunks":c.max_task_chunks,"maxRequests":c.max_requests,"sendCharacters":characters,"sendBytes":bytes,"estimatedTokens":null,"tokenizer":"unavailable","usedPayloadBytes":used,"additionalPayloadBytesUpperBound":added_bytes,"peakPayloadBytesUpperBound":used+added_bytes,"cachePayloadLimit":CACHE_BUDGET,"dimensionEstimate":dimension,"dimensionIsKnown":s.conn.query_row("SELECT count(*)>0 FROM semantic.spaces WHERE profile_key=?",[c.stamp()],|r|r.get::<_,bool>(0)).map_err(sql_err)?}});
    let mut p = info.clone();
    p["fingerprint"] = json!(vectors::hash(&info.to_string()));
    Ok((p, todo, c))
}
impl Store {
    pub fn semantic_checkpoint(
        &mut self,
        w: &Work,
        c: &Config,
        generation: i64,
        inputs: &[String],
        fresh: &[Vec<f32>],
    ) -> Result<bool> {
        if !self.semantic_valid(w, c, generation)? {
            return Ok(false);
        }
        if inputs.is_empty()
            || inputs.len() != fresh.len()
            || inputs.len() > c.batch_size
            || inputs.iter().any(|v| {
                v.chars().count() > c.max_input_characters
                    || !w.samples.iter().any(|p| p.text == *v)
            })
        {
            return Err(err("SEMANTIC_RESPONSE", "片段批次无效"));
        }
        let checked = fresh
            .iter()
            .map(|v| crate::semantic::normalized(v))
            .collect::<Result<Vec<_>>>()?;
        if checked.iter().any(|v| v.len() != checked[0].len()) {
            return Err(err("SEMANTIC_DIMENSION", "批次向量维数不一致"));
        }
        let tx = self.conn.transaction().map_err(sql_err)?;
        let space = vectors::ensure_space(&tx, &c.stamp(), checked[0].len())?;
        for (text, v) in inputs.iter().zip(checked) {
            if w.force {
                tx.execute("INSERT INTO semantic.staged VALUES(?,?,?,?,?,?) ON CONFLICT(file_id,stamp,model_key,chunk_hash) DO UPDATE SET vector=excluded.vector,dimension=excluded.dimension",params![w.id,w.stamp,c.stamp(),vectors::hash(text),vectors::encode(&v)?,v.len() as i64]).map_err(sql_err)?;
            } else {
                tx.execute("INSERT INTO semantic.embeddings VALUES(?,?,?,?,1,?) ON CONFLICT(chunk_hash,model_space_id) DO UPDATE SET vector=excluded.vector",params![vectors::hash(text),space,vectors::encode(&v)?,v.len() as i64,vectors::ENCODER]).map_err(sql_err)?;
            }
        }
        tx.execute("INSERT INTO semantic.coverage VALUES(?,?,?,?,?,'partial',?) ON CONFLICT(file_id,model_key) DO UPDATE SET stamp=excluded.stamp,projection=excluded.projection,expected=excluded.expected,state='partial',generation=excluded.generation",params![w.id,c.stamp(),w.stamp,projection(c),w.samples.len() as i64,generation]).map_err(sql_err)?;
        tx.execute(
            "UPDATE semantic.runs SET checkpoints=checkpoints+1 WHERE generation=?",
            [generation],
        )
        .map_err(sql_err)?;
        let completed = w
            .samples
            .iter()
            .zip(&w.cached_vectors)
            .filter(|(p, v)| v.is_some() || inputs.contains(&p.text))
            .count();
        tx.execute("UPDATE semantic.run_files SET completed=?,state='partial' WHERE generation=? AND file_id=?",params![completed as i64,generation,w.id]).map_err(sql_err)?;
        if vectors::payload_bytes(&tx)? > CACHE_BUDGET {
            return Err(err(
                "SEMANTIC_LIMIT",
                "语义缓存达到 32 MiB，请清理或缩小范围",
            ));
        }
        tx.commit().map_err(sql_err)?;
        Ok(true)
    }
    pub fn semantic_valid(&self, w: &Work, c: &Config, generation: i64) -> Result<bool> {
        let active: bool = self
            .conn
            .query_row(
                "SELECT generation=? AND state='running' FROM semantic.control WHERE id=1",
                [generation],
                |r| r.get(0),
            )
            .map_err(sql_err)?;
        Ok(active
            && self.semantic_config()? == *c
            && self.semantic_stamp_for(&w.id)?.as_ref() == Some(&w.stamp)
            && self.semantic_file_current(&w.id)?)
    }
    pub fn semantic_reserve_batch(
        &self,
        w: &Work,
        c: &Config,
        g: i64,
        inputs: &[String],
    ) -> Result<bool> {
        if !self.semantic_valid(w, c, g)? {
            return Ok(false);
        }
        let chars = inputs.iter().map(|v| v.chars().count()).sum::<usize>();
        let bytes = inputs.iter().map(String::len).sum::<usize>();
        let changed=self.conn.execute("UPDATE semantic.runs SET requests=requests+1,characters=characters+?,bytes=bytes+?,inputs=inputs+? WHERE generation=? AND state='running' AND requests<? AND characters+?<=? AND inputs+?<=?",params![chars as i64,bytes as i64,inputs.len() as i64,g,c.max_requests as i64,chars as i64,c.max_task_characters as i64,inputs.len() as i64,c.max_task_chunks as i64]).map_err(sql_err)?;
        if changed != 1 {
            return Err(err("SEMANTIC_LIMIT", "任务预算已用完，请重新预览剩余片段"));
        }
        self.conn
            .execute(
                "UPDATE semantic.control SET requested=requested+1 WHERE generation=?",
                [g],
            )
            .map_err(sql_err)?;
        Ok(true)
    }
    pub fn semantic_batch_status(&self) -> Result<Value> {
        let run:Option<String>=self.conn.query_row("SELECT json_object('generation',generation,'state',state,'requests',requests,'characters',characters,'bytes',bytes,'inputs',inputs,'checkpoints',checkpoints,'error',error,'plan',json(plan)) FROM semantic.runs ORDER BY generation DESC LIMIT 1",[],|r|r.get(0)).optional().map_err(sql_err)?;
        let c = self.semantic_config()?;
        let current = if self.search_enabled()? {
            self.semantic_stamps_scoped(&Query::default())?
        } else {
            HashMap::new()
        };
        let mut st=self.conn.prepare("SELECT file_id,stamp FROM semantic.coverage WHERE model_key=? AND state='complete' AND projection=?").map_err(sql_err)?;
        let rows = st
            .query_map(params![c.stamp(), projection(&c)], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(sql_err)?;
        let mut complete = 0;
        for row in rows {
            let (id, stamp) = row.map_err(sql_err)?;
            if current.get(&id) == Some(&stamp) {
                complete += 1;
            }
        }
        let recent:String=self.conn.query_row("SELECT json_group_array(json_object('generation',generation,'state',state,'requests',requests,'characters',characters,'bytes',bytes,'inputs',inputs,'checkpoints',checkpoints,'error',error)) FROM (SELECT * FROM semantic.runs ORDER BY generation DESC LIMIT 8)",[],|r|r.get(0)).map_err(sql_err)?;
        let files:String=self.conn.query_row("SELECT json_group_array(json_object('fileId',file_id,'revision',revision,'identity',identity,'bodyHash',body_hash,'stamp',stamp,'expected',expected,'completed',completed,'state',state)) FROM semantic.run_files WHERE generation=(SELECT max(generation) FROM semantic.runs)",[],|r|r.get(0)).map_err(sql_err)?;
        Ok(
            json!({"completeRecords":complete,"lastRun":run.map(|r|serde_json::from_str::<Value>(&r)).transpose().map_err(|e|err("SEMANTIC_CACHE",e))?,"files":serde_json::from_str::<Value>(&files).map_err(|e|err("SEMANTIC_CACHE",e))?,"recentRuns":serde_json::from_str::<Value>(&recent).map_err(|e|err("SEMANTIC_CACHE",e))?}),
        )
    }
}

#[cfg(test)]
#[path = "semantic_batches_tests.rs"]
mod tests;
