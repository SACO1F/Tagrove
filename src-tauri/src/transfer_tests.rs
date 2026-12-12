use crate::{
    db::Store,
    fsops,
    model::*,
    transfer::{self, Control},
};
use serde_json::json;
use std::{fs, path::Path, sync::atomic::Ordering, time::Instant};
struct Fixture {
    _root: crate::fsops::TmpDir,
    store: Store,
    files: std::path::PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = crate::fsops::TmpDir::new();
        let files = root.path().join("文件");
        fs::create_dir(&files).unwrap();
        let store = Store::open(&root.path().join("库")).unwrap();
        Self {
            _root: root,
            store,
            files,
        }
    }
    fn add(&mut self, name: &str) -> FileRecord {
        let path = self.files.join(name);
        fs::write(&path, b"synthetic portable content").unwrap();
        self.store
            .add_file_with_ai(&fsops::inspect(&path).unwrap(), false)
            .unwrap();
        let result = self.store.query(&Query::default()).unwrap();
        let fid = result["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == name)
            .unwrap()["id"]
            .as_str()
            .unwrap();
        self.store.file(fid).unwrap()
    }
    fn pack(&self, ids: &[String]) -> std::path::PathBuf {
        let plan = self.store.transfer_plan(&json!({"ids":ids})).unwrap();
        let fingerprint = plan.info["fingerprint"].as_str().unwrap().to_string();
        let path = self.files.join(format!("{}.sqtagpack", id()));
        transfer::export(plan, &path, &fingerprint, &Control::default()).unwrap();
        path
    }
}
#[test]
fn full_folder_names_survive_package_handoff_and_legacy_names_recover_identity() {
    use sha2::{Digest, Sha256};
    let name = "这是需要完整保留的文件夹名称".repeat(4);
    let mut a = Fixture::new();
    a.files = a.files.join(&name);
    fs::create_dir_all(&a.files).unwrap();
    let f = a.add("长目录.txt");
    let tag = f.tags.iter().find(|t| t.source == "folder").unwrap();
    assert_eq!(tag.name, name);
    let tid = tag.id.clone();
    let pack = a.pack(&[f.id.clone()]);
    let mut b = Fixture::new();
    let control = Control::default();
    let preview = transfer::preview(&pack, &control).unwrap();
    let imported = b
        .store
        .import_package(
            &pack,
            &b.files.clone(),
            preview["fingerprint"].as_str().unwrap(),
            &control,
        )
        .unwrap();
    let copy = b.store.file(imported["ids"][0].as_str().unwrap()).unwrap();
    assert!(copy
        .tags
        .iter()
        .any(|t| t.source == "folder" && t.name == name));
    let legacy = format!(
        "{}…{}",
        name.chars().take(31).collect::<String>(),
        &format!("{:x}", Sha256::digest(name.as_bytes()))[..8]
    );
    a.store
        .conn
        .execute(
            "UPDATE tags SET name=?,name_key=? WHERE id=?",
            rusqlite::params![legacy, key(&legacy), tid],
        )
        .unwrap();
    a.store.restore_full_folder_names().unwrap();
    let restored = a.store.file(&f.id).unwrap();
    assert!(restored.tags.iter().any(|t| t.id == tid && t.name == name));
    a.store.restore_full_folder_names().unwrap();
    let root = a.store.root.clone();
    drop(a.store);
    let store = Store::open(&root).unwrap();
    assert!(store
        .file(&f.id)
        .unwrap()
        .tags
        .iter()
        .any(|t| t.id == tid && t.name == name));
}
#[test]
fn transfer_round_trip_additive_tags_notes_favorites_and_ai_provenance() {
    let mut a = Fixture::new();
    let f = a.add("中文 原图.txt");
    let manual = a.store.create_tag("手工").unwrap();
    let ai = a.store.create_tag_with_source("待确认", "ai").unwrap();
    let accepted = a.store.create_tag_with_source("已确认", "ai").unwrap();
    a.store
        .conn
        .execute(
            "UPDATE files SET note='资料备注',note_key='资料备注',favorite=1 WHERE id=?",
            [&f.id],
        )
        .unwrap();
    for (tid, source, meta) in [
        (&manual.id, "manual", json!({})),
        (
            &ai.id,
            "ai",
            json!({"model":"synthetic","reason":"test","updatedAt":now(),"confirmed":false}),
        ),
        (
            &accepted.id,
            "ai",
            json!({"model":"synthetic","reason":"test","updatedAt":now(),"confirmed":true}),
        ),
    ] {
        a.store
            .conn
            .execute(
                "INSERT INTO file_tags(file_id,tag_id,source,ai_meta) VALUES(?,?,?,?)",
                rusqlite::params![f.id, tid, source, meta.to_string()],
            )
            .unwrap();
    }
    let path = a.pack(&[f.id.clone()]);
    let mut b = Fixture::new();
    let old = b.add("已有.txt");
    let reused = b.store.create_tag("手工").unwrap();
    let control = Control::default();
    let preview = transfer::preview(&path, &control).unwrap();
    assert_eq!(preview["fileCount"], 1);
    let imported = b
        .store
        .import_package(
            &path,
            &b.files.clone(),
            preview["fingerprint"].as_str().unwrap(),
            &control,
        )
        .unwrap();
    let record = b.store.file(imported["ids"][0].as_str().unwrap()).unwrap();
    assert_eq!(record.name, "中文 原图.txt");
    assert_eq!(record.note, "资料备注");
    assert!(record.favorite);
    assert_eq!(record.added, f.added);
    assert_eq!(record.modified, f.modified);
    assert_eq!(fs::read(&record.path).unwrap(), fs::read(&f.path).unwrap());
    assert_eq!(
        record.tags.iter().find(|t| t.name == "手工").unwrap().id,
        reused.id
    );
    assert!(
        !record
            .tags
            .iter()
            .find(|t| t.name == "待确认")
            .unwrap()
            .ai
            .as_ref()
            .unwrap()
            .confirmed
    );
    assert!(!b
        .store
        .tag_pool()
        .unwrap()
        .iter()
        .any(|t| t.name == "待确认"));
    assert!(b.store.floating_presets().unwrap()["ids"]
        .as_array()
        .unwrap()
        .contains(&json!(
            record.tags.iter().find(|t| t.name == "已确认").unwrap().id
        )));
    assert_eq!(b.store.file(&old.id).unwrap().note, "");
    assert!(record.ai_task.is_none());
    b.store.validate().unwrap();
    assert!(b
        .store
        .import_package(
            &path,
            &b.files.clone(),
            preview["fingerprint"].as_str().unwrap(),
            &control
        )
        .unwrap_err()
        .contains("PACKAGE_ALREADY_IMPORTED"));
    assert_eq!(b.store.bootstrap().unwrap()["counts"]["all"], 2);
    let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    use std::io::Read;
    let mut manifest = String::new();
    zip.by_name("manifest.json")
        .unwrap()
        .read_to_string(&mut manifest)
        .unwrap();
    assert!(!manifest.contains(&a.files.to_string_lossy().to_string()));
    assert!(!manifest.contains("endpoint"));
}
#[test]
fn transfer_missing_changed_preview_and_existing_outputs_are_rejected() {
    let mut a = Fixture::new();
    let f = a.add("资料.txt");
    let plan = a.store.transfer_plan(&json!({"ids":[f.id]})).unwrap();
    let fingerprint = plan.info["fingerprint"].as_str().unwrap().to_string();
    fs::write(&f.path, b"changed").unwrap();
    let target = a.files.join("pack.sqtagpack");
    assert!(transfer::export(plan, &target, &fingerprint, &Control::default()).is_err());
    assert!(!target.exists());
    fs::remove_file(&f.path).unwrap();
    let plan = a.store.transfer_plan(&json!({"ids":[f.id]})).unwrap();
    assert_eq!(plan.info["missing"].as_array().unwrap().len(), 1);
    let mut a = Fixture::new();
    let f = a.add("资料.txt");
    let target = a.pack(&[f.id]);
    let before = fs::read(&target).unwrap();
    let plan = a.store.transfer_plan(&json!({})).unwrap();
    let fingerprint = plan.info["fingerprint"].as_str().unwrap().to_string();
    assert!(transfer::export(plan, &target, &fingerprint, &Control::default()).is_err());
    assert_eq!(before, fs::read(target).unwrap());
}
fn corrupt(input: &Path, output: &Path, extra: bool) {
    use std::io::{Read, Write};
    let mut archive = zip::ZipArchive::new(fs::File::open(input).unwrap()).unwrap();
    let mut zip = zip::ZipWriter::new(fs::File::create(output).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for i in 0..archive.len() {
        let mut f = archive.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        let mut bytes = vec![];
        f.read_to_end(&mut bytes).unwrap();
        if !extra && name.starts_with("files/") {
            bytes[0] ^= 1;
        }
        zip.start_file(name, options).unwrap();
        zip.write_all(&bytes).unwrap();
    }
    if extra {
        zip.start_file("../escape.txt", options).unwrap();
        zip.write_all(b"escape").unwrap();
    }
    zip.finish().unwrap();
}
#[test]
fn transfer_corruption_and_traversal_never_change_library_or_destination() {
    let mut a = Fixture::new();
    let f = a.add("文件.txt");
    let pack = a.pack(&[f.id]);
    let mut b = Fixture::new();
    for extra in [false, true] {
        let bad = a.files.join(format!("bad-{extra}.sqtagpack"));
        corrupt(&pack, &bad, extra);
        assert!(transfer::preview(&bad, &Control::default()).is_err());
        assert!(b
            .store
            .import_package(&bad, &b.files.clone(), "unused", &Control::default())
            .is_err());
        assert_eq!(b.store.bootstrap().unwrap()["counts"]["all"], 0);
        assert_eq!(fs::read_dir(&b.files).unwrap().count(), 0);
    }
}
#[test]
fn transfer_cancellation_rolls_back_without_touching_originals() {
    let mut a = Fixture::new();
    let f = a.add("文件.txt");
    let plan = a.store.transfer_plan(&json!({"ids":[f.id]})).unwrap();
    let fingerprint = plan.info["fingerprint"].as_str().unwrap().to_string();
    let c = Control::default();
    c.cancel.store(true, Ordering::SeqCst);
    let path = a.files.join("cancel.sqtagpack");
    assert!(transfer::export(plan, &path, &fingerprint, &c)
        .unwrap_err()
        .contains("TRANSFER_CANCELLED"));
    assert!(!path.exists());
    assert!(Path::new(&f.path).exists());
}
#[test]
fn transfer_database_failure_cleans_only_own_copies() {
    let mut a = Fixture::new();
    let f = a.add("文件.txt");
    let pack = a.pack(&[f.id]);
    let mut b = Fixture::new();
    fs::write(b.files.join("保留.txt"), b"keep").unwrap();
    let preview = transfer::preview(&pack, &Control::default()).unwrap();
    b.store.conn.execute_batch("CREATE TRIGGER reject_import BEFORE INSERT ON files BEGIN SELECT RAISE(ABORT,'synthetic failure'); END;").unwrap();
    assert!(b
        .store
        .import_package(
            &pack,
            &b.files.clone(),
            preview["fingerprint"].as_str().unwrap(),
            &Control::default()
        )
        .is_err());
    assert_eq!(b.store.bootstrap().unwrap()["counts"]["all"], 0);
    assert_eq!(fs::read_dir(&b.files).unwrap().count(), 1);
    assert_eq!(fs::read(b.files.join("保留.txt")).unwrap(), b"keep");
    assert!(!b.store.root.join("transfer-state.json").exists());
}
#[test]
fn transfer_interrupted_import_recovery_preserves_copies_and_explains_result() {
    let mut f = Fixture::new();
    let root = f.store.root.clone();
    let retained = f.files.join("未完成资料");
    fs::create_dir(&retained).unwrap();
    fs::write(retained.join("保留.txt"), b"keep").unwrap();
    fs::write(
        root.join("transfer-state.json"),
        json!({"packageId":id(),"receipt":"packageReceipt:test","path":retained}).to_string(),
    )
    .unwrap();
    drop(f.store);
    f.store = Store::open(&root).unwrap();
    assert!(f.store.recovery_notice.contains("导入中断"));
    assert!(retained.join("保留.txt").exists());
    assert!(!root.join("transfer-state.json").exists());
}
#[test]
fn beta_large_library_query_baseline() {
    let f = Fixture::new();
    let t = Instant::now();
    f.store.conn.execute_batch("BEGIN").unwrap();
    for i in 0..10000 {
        let fid = format!("benchmark-{i}");
        f.store.conn.execute("INSERT INTO files(id,path,path_key,parent,name,name_key,extension,kind,bytes,modified,added,revision,identity,note,note_key) VALUES(?,?,?,'synthetic',?,?,'txt','text',100,0,0,'synthetic','synthetic',?,?)",rusqlite::params![fid,fid,fid,format!("资料{i}.txt"),format!("资料{i}.txt"),format!("项目{i}"),format!("项目{i}")]).unwrap();
    }
    f.store.conn.execute_batch("COMMIT").unwrap();
    let seed = t.elapsed();
    let start = Instant::now();
    let q = Query {
        text: "项目9999".into(),
        limit: 100,
        ..Default::default()
    };
    for _ in 0..100 {
        assert_eq!(f.store.query(&q).unwrap()["total"], 1);
    }
    println!(
        "BETA_BASELINE 10000 rows: seed={seed:?}, 100 search+page={:?}",
        start.elapsed()
    );
    f.store.validate().unwrap();
}

#[test]
fn transfer_duplicate_names_remain_distinct() {
    let mut a = Fixture::new();
    let f = a.add("同名.txt");
    let another = a.files.join("另一目录");
    fs::create_dir(&another).unwrap();
    fs::write(another.join("同名.txt"), b"different").unwrap();
    a.store
        .add_file_with_ai(&fsops::inspect(&another.join("同名.txt")).unwrap(), false)
        .unwrap();
    let pack = a.pack(&[]);
    let mut b = Fixture::new();
    let preview = transfer::preview(&pack, &Control::default()).unwrap();
    let result = b
        .store
        .import_package(
            &pack,
            &b.files.clone(),
            preview["fingerprint"].as_str().unwrap(),
            &Control::default(),
        )
        .unwrap();
    let records: Vec<_> = result["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| b.store.file(i.as_str().unwrap()).unwrap())
        .collect();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].name, records[1].name);
    assert_ne!(records[0].path, records[1].path);
    assert_ne!(
        fs::read(&records[0].path).unwrap(),
        fs::read(&records[1].path).unwrap()
    );
    assert!(Path::new(&f.path).exists());
}
#[test]
fn transfer_changed_manifest_requires_new_preview() {
    let mut a = Fixture::new();
    let f = a.add("文件.txt");
    let pack = a.pack(&[f.id]);
    let mut b = Fixture::new();
    assert!(b
        .store
        .import_package(&pack, &b.files.clone(), "stale", &Control::default())
        .unwrap_err()
        .contains("TRANSFER_CHANGED"));
    assert_eq!(fs::read_dir(&b.files).unwrap().count(), 0);
}
#[test]
fn beta_wal_recovers_after_real_process_abort() {
    let root = crate::fsops::TmpDir::new();
    let dbroot = root.path().join("crash-library");
    let store = Store::open(&dbroot).unwrap();
    drop(store);
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "transfer_tests::beta_abort_child",
            "--nocapture",
        ])
        .env("SHIQIAN_CRASH_TEST_ROOT", &dbroot)
        .status()
        .unwrap();
    assert!(!status.success());
    let store = Store::open(&dbroot).unwrap();
    store.validate().unwrap();
    assert_eq!(
        store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM tags WHERE name='已提交'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
    assert_eq!(
        store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM tags WHERE name='未提交'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
}
#[test]
#[ignore = "Only invoked by the guarded process-abort recovery test"]
fn beta_abort_child() {
    let root =
        std::env::var_os("SHIQIAN_CRASH_TEST_ROOT").expect("Must be an isolated recovery test");
    let mut store = Store::open(Path::new(&root)).unwrap();
    store.create_tag("已提交").unwrap();
    store.conn.execute_batch("BEGIN IMMEDIATE").unwrap();
    store.create_tag("未提交").unwrap();
    std::process::abort();
}

#[test]
fn transfer_supports_long_chinese_source_and_destination_paths() {
    let mut a = Fixture::new();
    let long = "长路径项目资料文件夹".repeat(3);
    let source = a.files.join(&long).join(&long).join(&long).join(&long);
    fs::create_dir_all(&source).unwrap();
    let path = source.join("完整文件名.txt");
    fs::write(&path, b"long path content").unwrap();
    assert!(path.to_string_lossy().len() > 260);
    a.store
        .add_file_with_ai(&fsops::inspect(&path).unwrap(), false)
        .unwrap();
    let pack = a.pack(&[]);
    let mut b = Fixture::new();
    let destination = b.files.join(&long).join(&long).join(&long);
    fs::create_dir_all(&destination).unwrap();
    let preview = transfer::preview(&pack, &Control::default()).unwrap();
    let result = b
        .store
        .import_package(
            &pack,
            &destination,
            preview["fingerprint"].as_str().unwrap(),
            &Control::default(),
        )
        .unwrap();
    let imported = b.store.file(result["ids"][0].as_str().unwrap()).unwrap();
    assert_eq!(imported.name, "完整文件名.txt");
    assert_eq!(fs::read(&imported.path).unwrap(), b"long path content");
}

fn add_transfer_fixture_at(store: &mut Store, path: &Path, content: &[u8]) -> FileRecord {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
    let meta = fsops::inspect(path).unwrap();
    store.add_file_with_ai(&meta, false).unwrap();
    let fid: String = store
        .conn
        .query_row("SELECT id FROM files WHERE path=?", [&meta.path], |r| {
            r.get(0)
        })
        .unwrap();
    store.file(&fid).unwrap()
}

fn rewrite_transfer_manifest(
    input: &Path,
    output: &Path,
    edit: impl FnOnce(&mut serde_json::Value),
) {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    let mut archive = zip::ZipArchive::new(fs::File::open(input).unwrap()).unwrap();
    let mut bytes = vec![];
    archive
        .by_name("manifest.json")
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    let mut manifest: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    edit(&mut manifest);
    let content = serde_json::to_vec(&manifest).unwrap();
    let checksum = format!("{:x}", Sha256::digest(&content));
    let mut output = zip::ZipWriter::new(fs::File::create(output).unwrap());
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let mut bytes = vec![];
        entry.read_to_end(&mut bytes).unwrap();
        let name = entry.name().unwrap().into_owned();
        output
            .start_file(name.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        output
            .write_all(match name.as_str() {
                "manifest.json" => &content,
                "manifest.sha256" => checksum.as_bytes(),
                _ => &bytes,
            })
            .unwrap();
    }
    output.finish().unwrap();
}

#[test]
fn transfer_groups_three_pic_and_five_desktop_files_by_original_parent() {
    let mut sender = Fixture::new();
    for (folder, count) in [("Pic", 3), ("Desktop", 5)] {
        for index in 0..count {
            let path = sender.files.join(folder).join(format!("图片-{index}.txt"));
            let file = add_transfer_fixture_at(
                &mut sender.store,
                &path,
                format!("{folder}/{index}").as_bytes(),
            );
            // Original directory grouping must survive removing its automatic tag.
            if index == 0 {
                sender
                    .store
                    .conn
                    .execute("DELETE FROM file_tags WHERE file_id=?", [&file.id])
                    .unwrap();
            }
        }
    }
    let package = sender.pack(&[]);
    let mut recipient = Fixture::new();
    let preview = transfer::preview(&package, &Control::default()).unwrap();
    let result = recipient
        .store
        .import_package(
            &package,
            &recipient.files.clone(),
            preview["fingerprint"].as_str().unwrap(),
            &Control::default(),
        )
        .unwrap();
    let root = Path::new(result["path"].as_str().unwrap());
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
    for (folder, count) in [("Pic", 3), ("Desktop", 5)] {
        assert_eq!(fs::read_dir(root.join(folder)).unwrap().count(), count);
        for index in 0..count {
            assert_eq!(
                fs::read(root.join(folder).join(format!("图片-{index}.txt"))).unwrap(),
                format!("{folder}/{index}").as_bytes()
            );
        }
    }
    assert_eq!(result["fileCount"], 8);
    recipient.store.validate().unwrap();
}

#[test]
fn transfer_same_folder_name_collisions_keep_both_files_and_contents() {
    let mut sender = Fixture::new();
    add_transfer_fixture_at(
        &mut sender.store,
        &sender.files.join("A/Pic/原图.txt"),
        b"first",
    );
    add_transfer_fixture_at(
        &mut sender.store,
        &sender.files.join("B/Pic/原图.txt"),
        b"second",
    );
    let package = sender.pack(&[]);
    let mut recipient = Fixture::new();
    let preview = transfer::preview(&package, &Control::default()).unwrap();
    let result = recipient
        .store
        .import_package(
            &package,
            &recipient.files.clone(),
            preview["fingerprint"].as_str().unwrap(),
            &Control::default(),
        )
        .unwrap();
    let folder = Path::new(result["path"].as_str().unwrap()).join("Pic");
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
    assert!(folder.join("原图.txt").is_file());
    assert!(folder.join("原图 (2).txt").is_file());
    let mut contents: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|f| fs::read(f.unwrap().path()).unwrap())
        .collect();
    contents.sort();
    assert_eq!(contents, vec![b"first".to_vec(), b"second".to_vec()]);
}

#[test]
fn transfer_legacy_v1_groups_folder_tags_and_rejects_unsafe_v2_folder() {
    let mut sender = Fixture::new();
    add_transfer_fixture_at(
        &mut sender.store,
        &sender.files.join("Pic/测试.txt"),
        b"legacy",
    );
    let package = sender.pack(&[]);
    let legacy = sender.files.join("legacy.sqtagpack");
    rewrite_transfer_manifest(&package, &legacy, |m| {
        m["format"] = json!(1);
        for entry in m["files"].as_array_mut().unwrap() {
            entry.as_object_mut().unwrap().remove("parentFolder");
        }
    });
    let mut recipient = Fixture::new();
    let preview = transfer::preview(&legacy, &Control::default()).unwrap();
    let result = recipient
        .store
        .import_package(
            &legacy,
            &recipient.files.clone(),
            preview["fingerprint"].as_str().unwrap(),
            &Control::default(),
        )
        .unwrap();
    assert!(Path::new(result["path"].as_str().unwrap())
        .join("Pic/测试.txt")
        .is_file());
    for name in ["../escape", "C:\\outside", "CON", ".."] {
        let invalid = sender.files.join(format!("{}.sqtagpack", id()));
        rewrite_transfer_manifest(&package, &invalid, |m| {
            m["files"][0]["parentFolder"] = json!(name)
        });
        assert!(
            transfer::preview(&invalid, &Control::default()).is_err(),
            "{name}"
        );
    }
}


fn portable_project(s: &mut Store, f: &FileRecord) -> serde_json::Value {
    let p=s.projects_mutate("projects.create",&json!({"name":"研究交接","goal":"保留决定与出处"})).unwrap()["project"].clone();
    s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":f.id,"expectedVersion":1,"expectedMemberVersion":0,"intent":"立面依据","state":"adopted"})).unwrap();
    p
}
fn portable_image_ref(s: &mut Store, p:&serde_json::Value, f:&FileRecord)->serde_json::Value {
    // The byte fixture is not decoded by the evidence service. A real image is used in desktop QA.
    let body=json!({"kind":"image","source":{"fileId":f.id,"revision":f.revision,"identity":f.identity},"rect":{"x":0.1,"y":0.2,"width":0.3,"height":0.4}});
    s.evidence_mutate("evidence.create",&json!({"projectId":p["id"],"body":body,"note":"合成区域出处"})).unwrap()
}
fn receive(b:&mut Fixture,pack:&Path)->serde_json::Value {
    let fp=transfer::preview(pack,&Default::default()).unwrap()["fingerprint"].as_str().unwrap().to_owned();
    b.store.import_package(pack,&b.files.clone(),&fp,&Default::default()).unwrap()
}
#[test]
fn project_package_roundtrip_maps_independent_objects_and_previews_origin_conflicts() {
    let mut a=Fixture::new();let f=a.add("same.png");let p=portable_project(&mut a.store,&f);
    portable_image_ref(&mut a.store,&p,&f);
    let pack=a.pack(&[f.id.clone()]);
    let mut b=Fixture::new();let imported=receive(&mut b,&pack);
    assert_ne!(imported["ids"][0],json!(f.id));
    let p2=b.store.projects_read("projects.list",&json!({})).unwrap()["projects"][0].clone();
    assert_ne!(p2["id"],p["id"]);assert_eq!(p2["goal"],p["goal"]);
    let detail=b.store.projects_read("projects.get",&json!({"id":p2["id"]})).unwrap();
    assert_eq!(detail["members"][0]["state"],"adopted");assert_eq!(detail["members"][0]["intent"],"立面依据");
    let refs=b.store.evidence_read("evidence.list",&json!({"projectId":p2["id"]})).unwrap();
    assert_eq!(refs["refs"][0]["validity"],"current");
    assert_eq!(refs["refs"][0]["body"]["source"]["fileId"],imported["ids"][0]);
    assert_eq!(refs["refs"][0]["body"]["rect"]["width"],0.3);
    let back=b.pack(&[imported["ids"][0].as_str().unwrap().into()]);
    let preview=transfer::preview_in_library(&back,&Default::default(),&a.store).unwrap();
    assert_eq!(preview["originConflicts"].as_array().unwrap().len(),3);
    let before=a.store.query(&Query::default()).unwrap();
    let fp=preview["fingerprint"].as_str().unwrap();
    assert!(a.store.import_package(&back,&a.files.clone(),fp,&Default::default()).unwrap_err().starts_with("TRANSFER_ORIGIN_CONFLICT"));
    assert_eq!(a.store.query(&Query::default()).unwrap(),before);
    assert!(!a.files.join(format!("拾签资料-{}",preview["packageId"].as_str().unwrap())).exists());
    let fp=transfer::preview(&pack,&Default::default()).unwrap()["fingerprint"].as_str().unwrap().to_owned();
    assert!(b.store.import_package(&pack,&b.files.clone(),&fp,&Default::default()).unwrap_err().starts_with("PACKAGE_ALREADY_IMPORTED"));
    let mut c=Fixture::new();receive(&mut c,&back);c.store.validate().unwrap();
    let cp=c.store.projects_read("projects.list",&json!({})).unwrap()["projects"][0].clone();
    assert_eq!(c.store.evidence_read("evidence.list",&json!({"projectId":cp["id"]})).unwrap()["refs"][0]["validity"],"current");
}
#[test]
fn project_package_partial_handoff_keeps_unincluded_reference_and_marks_scope() {
    let mut a=Fixture::new();let included=a.add("included.txt");let omitted=a.add("omitted.png");
    let p=portable_project(&mut a.store,&included);
    a.store.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":omitted.id,"expectedVersion":2,"expectedMemberVersion":0,"intent":"仅出处","state":"considering"})).unwrap();
    portable_image_ref(&mut a.store,&p,&omitted);
    let pack=a.pack(&[included.id]);let preview=transfer::preview(&pack,&Default::default()).unwrap();
    assert_eq!(preview["omittedMemberCount"],1);assert_eq!(preview["excerptOnlyCount"],1);
    let mut b=Fixture::new();receive(&mut b,&pack);
    let p=b.store.projects_read("projects.list",&json!({})).unwrap()["projects"][0].clone();
    let refs=b.store.evidence_read("evidence.list",&json!({"projectId":p["id"]})).unwrap();
    assert_eq!(refs["total"],1);assert_eq!(refs["refs"][0]["fileId"],serde_json::Value::Null);
    assert_eq!(refs["refs"][0]["validity"],"unverifiable");
    assert_eq!(refs["refs"][0]["note"],"合成区域出处");
}
#[test]
fn project_package_stale_source_is_not_rebound_to_new_original() {
    let mut a=Fixture::new();let f=a.add("changed.png");let p=portable_project(&mut a.store,&f);
    portable_image_ref(&mut a.store,&p,&f);
    fs::write(&f.path,b"changed original with a new revision").unwrap();
    a.store.add_file_with_ai(&fsops::inspect(Path::new(&f.path)).unwrap(),false).unwrap();
    let pack=a.pack(&[f.id]);let mut b=Fixture::new();receive(&mut b,&pack);
    let p=b.store.projects_read("projects.list",&json!({})).unwrap()["projects"][0].clone();
    assert_eq!(b.store.evidence_read("evidence.list",&json!({"projectId":p["id"]})).unwrap()["refs"][0]["validity"],"needs_review");
}
#[test]
fn project_package_identical_content_preserves_distinct_logical_files() {
    let mut a=Fixture::new();let f=a.add("one.txt");let g=a.add("two.txt");let p=portable_project(&mut a.store,&f);
    a.store.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":g.id,"expectedVersion":2,"expectedMemberVersion":0,"intent":"另一用途","state":"rejected"})).unwrap();
    let pack=a.pack(&[f.id,g.id]);let mut b=Fixture::new();let imported=receive(&mut b,&pack);
    assert_eq!(imported["ids"].as_array().unwrap().len(),2);assert_ne!(imported["ids"][0],imported["ids"][1]);
    let count:i64=b.store.conn.query_row("SELECT count(*) FROM project_files",[],|r|r.get(0)).unwrap();assert_eq!(count,2);
}
#[test]
fn project_package_fingerprint_covers_metadata_and_full_backup_keeps_origins() {
    let mut a=Fixture::new();let f=a.add("backup.png");let p=portable_project(&mut a.store,&f);portable_image_ref(&mut a.store,&p,&f);
    let old=a.store.transfer_plan(&json!({"ids":[f.id]})).unwrap().info["fingerprint"].clone();
    a.store.projects_mutate("projects.update",&json!({"id":p["id"],"expectedVersion":2,"name":"更新的目标","goal":"已改","state":"archived"})).unwrap();
    let plan=a.store.transfer_plan(&json!({"ids":[f.id]})).unwrap();assert_ne!(plan.info["fingerprint"],old);
    let pack=a.pack(&[f.id.clone()]);let mut b=Fixture::new();let imported=receive(&mut b,&pack);
    let backup=b.files.join("full.sqtagbackup");b.store.export_backup(&backup).unwrap();
    let mut restored=Store::open(&b.files.join("restored-library")).unwrap();restored.restore_backup(&backup).unwrap();restored.validate().unwrap();
    let rb=restored.transfer_plan(&json!({"ids":imported["ids"]})).unwrap();assert_eq!(rb.info["projectCount"],1);
    let back=b.files.join("restored.sqtagpack");let fp=rb.info["fingerprint"].as_str().unwrap().to_owned();transfer::export(rb,&back,&fp,&Default::default()).unwrap();
    assert_eq!(transfer::preview_in_library(&back,&Default::default(),&a.store).unwrap()["originConflicts"].as_array().unwrap().len(),3);
}

#[test]
fn project_package_text_anchor_revalidates_against_local_extraction() {
    let mut a=Fixture::new();let original=a.add("quote.txt");
    fs::write(&original.path,"前😀精确摘录\n合成出处").unwrap();
    a.store.add_file_with_ai(&fsops::inspect(Path::new(&original.path)).unwrap(),false).unwrap();
    a.store.search_control("enable").unwrap();while let Some(w)=a.store.search_next().unwrap(){a.store.search_commit(&w,crate::search::read(&w)).unwrap();}
    let f=a.store.file(&original.id).unwrap();let p=portable_project(&mut a.store,&f);
    let anchor=a.store.anchor_document(&f).unwrap().anchor(crate::anchors::Range{start:1,end:6},None).unwrap();
    a.store.evidence_mutate("evidence.create",&json!({"projectId":p["id"],"body":{"kind":"text","anchor":anchor},"note":"多字节出处"})).unwrap();
    let pack=a.pack(&[f.id]);let mut b=Fixture::new();receive(&mut b,&pack);
    let p=b.store.projects_read("projects.list",&json!({})).unwrap()["projects"][0].clone();
    let refs=||json!({"projectId":p["id"]});
    assert_eq!(b.store.evidence_read("evidence.list",&refs()).unwrap()["refs"][0]["validity"],"unverifiable");
    b.store.search_control("enable").unwrap();while let Some(w)=b.store.search_next().unwrap(){b.store.search_commit(&w,crate::search::read(&w)).unwrap();}
    let r=b.store.evidence_read("evidence.list",&refs()).unwrap();assert_eq!(r["refs"][0]["validity"],"current");assert_eq!(r["refs"][0]["body"]["anchor"]["quote"],"😀精确摘录");
}
#[test]
fn project_package_rejects_forged_mapping_unknown_fields_and_invalid_versions() {
    let mut a=Fixture::new();let f=a.add("guard.png");let p=portable_project(&mut a.store,&f);portable_image_ref(&mut a.store,&p,&f);let pack=a.pack(&[f.id]);
    for mode in 0..7 {
        let bad=a.files.join(format!("forged-{mode}.sqtagpack"));
        rewrite_transfer_manifest(&pack,&bad,|m|match mode {
            0=>m["format"]=json!(7),
            1=>m["projects"]["projects"][0]["members"][0]["file"]=json!(999),
            2=>m["projects"]["projects"][0]["references"][0]["body"]["rect"]["width"]=json!(2),
            3=>m["projects"]["projects"][0]["references"][0]["body"]["source"]["fileId"]=json!("other-file"),
            4=>m["projects"]["sql"]=json!("DROP TABLE files"),
            5=>m["format"]=json!(999),
            _=>{m.as_object_mut().unwrap().remove("projects");},
        });
        assert!(transfer::preview(&bad,&Default::default()).is_err(),"mode {mode}");
    }
}
#[test]
fn project_package_failure_rolls_back_projects_origins_receipt_and_extracted_files() {
    let mut a=Fixture::new();let f=a.add("rollback.txt");portable_project(&mut a.store,&f);let pack=a.pack(&[f.id]);
    let mut b=Fixture::new();b.store.conn.execute_batch("CREATE TEMP TRIGGER reject_project BEFORE INSERT ON projects BEGIN SELECT RAISE(ABORT,'synthetic injected failure'); END").unwrap();
    let fp=transfer::preview(&pack,&Default::default()).unwrap()["fingerprint"].as_str().unwrap().to_owned();
    assert!(b.store.import_package(&pack,&b.files.clone(),&fp,&Default::default()).is_err());
    for table in ["projects","project_files","evidence_refs","files"] {assert_eq!(b.store.conn.query_row(&format!("SELECT count(*) FROM {table}"),[],|r|r.get::<_,i64>(0)).unwrap(),0);}
    assert_eq!(b.store.conn.query_row("SELECT count(*) FROM settings WHERE key LIKE 'portableOrigin:%' OR key LIKE 'packageReceipt:%'",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    assert_eq!(fs::read_dir(&b.files).unwrap().count(),0);assert!(!b.store.root.join("transfer-state.json").exists());
    b.store.conn.execute_batch("DROP TRIGGER reject_project").unwrap();receive(&mut b,&pack);
}

#[test]
fn selected_board_handoff_maps_cards_sources_and_missing_placeholders() {
    use serde_json::Value;

    let mut sender = Fixture::new();
    let included = sender.add("included.png");
    let omitted = sender.add("omitted.png");
    let outside = sender.add("private.png");
    let project = portable_project(&mut sender.store, &included);
    let membership = |file: &FileRecord, version| json!({
        "projectId":project["id"], "fileId":file.id,"expectedVersion":version,
        "expectedMemberVersion":0,"intent":"交接样本","state":"reference",
    });
    sender.store.projects_mutate("projects.members.put", &membership(&omitted, 2)).unwrap();
    sender.store.projects_mutate("projects.members.put", &membership(&outside, 3)).unwrap();
    let original = portable_image_ref(&mut sender.store, &project, &included)["ref"].clone();
    let excerpt = portable_image_ref(&mut sender.store, &project, &omitted)["ref"].clone();
    let deleted = portable_image_ref(&mut sender.store, &project, &omitted)["ref"].clone();
    let private = portable_image_ref(&mut sender.store, &project, &outside)["ref"].clone();
    let board = sender.store.boards_mutate("boards.create", &json!({"projectId":project["id"],"title":"边界观察"})).unwrap()["board"].clone();
    let node = |id, parent: Option<&str>, content: Value| json!({"op":"putNode","expectedVersion":0,
        "node":{"id":id,"version":1,"x":0,"y":0,"width":240,"height":160,"parentId":parent,"content":content}
    });
    let link = |id, source, target, label| json!({"op":"putEdge","expectedVersion":0,
        "edge":{"id":id,"version":1,"source":source,"target":target,"relation":"supports","label":label}
    });
    let board = sender.store.boards_mutate("boards.apply", &json!({"boardId":board["id"],"expectedVersion":1,"changes":[
        node("group",None,json!({"kind":"group","title":"内部工作组"})),
        node("note",Some("group"),json!({"kind":"text","text":"可分享结论"})),
        node("original",None,json!({"kind":"reference","referenceId":original["id"]})),
        node("excerpt",None,json!({"kind":"reference","referenceId":excerpt["id"]})),
        node("deleted",None,json!({"kind":"reference","referenceId":deleted["id"]})),
        node("private",None,json!({"kind":"reference","referenceId":private["id"]})),
        link("visible","note","original","公开关系"),link("hidden","note","private","内部关系"),
    ]})).unwrap()["board"].clone();
    sender.store.evidence_mutate("evidence.update", &json!({"id":deleted["id"],"expectedVersion":deleted["version"],"state":"deleted","note":"已删除的内部备注"})).unwrap();
    let selection = json!({"boardId":board["id"],"expectedVersion":board["version"],"nodeIds":["note","original","excerpt","deleted"]});
    let input = |files: Value| json!({"boardSelection":selection,"ids":files});
    assert!(sender.store.transfer_plan(&input(json!([outside.id]))).err().unwrap().starts_with("TRANSFER_SCOPE:"));
    assert!(sender.store.transfer_plan(&json!({"boardSelection":null})).is_err());
    let mut stale = input(json!([]));
    stale["boardSelection"]["expectedVersion"] = json!(1);
    assert!(sender.store.transfer_plan(&stale).err().unwrap().starts_with("BOARD_CONFLICT:"));

    let export = |files: Value| {
        let plan = sender.store.transfer_plan(&input(files)).unwrap();
        assert_eq!(plan.info["boardCardCount"], 4);
        assert_eq!(plan.info["boardMissingReferenceCount"], 1);
        assert_eq!(plan.info["boardOriginals"].as_array().unwrap().len(), 2);
        let hash = plan.info["fingerprint"].as_str().unwrap().to_owned();
        let path = sender.files.join(format!("{}.sqtagpack",id()));
        transfer::export(plan,&path,&hash,&Control::default()).unwrap();
        path
    };
    let with_file = export(json!([included.id]));
    let only_cards = export(json!([]));
    let mut manifest = zip::ZipArchive::new(fs::File::open(&with_file).unwrap()).unwrap();
    let raw = std::io::read_to_string(manifest.by_name("manifest.json").unwrap()).unwrap();
    let manifest: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(manifest["format"],10);
    for hidden in ["内部工作组","内部关系","已删除的内部备注","保留决定与出处","private.png",private["id"].as_str().unwrap()] {
        assert!(!raw.contains(hidden));
    }
    let forged = sender.files.join("forged-board.sqtagpack");
    rewrite_transfer_manifest(&with_file,&forged, |m| {
        m["projects"]["projects"][0]["board"]["snapshot"]["nodes"]["original"]["content"]["referenceId"] = json!("forged-source");
    });
    assert!(transfer::preview(&forged,&Control::default()).unwrap_err().contains("卡片或引用映射"));

    for (pack, file_count) in [(&with_file,1),(&only_cards,0)] {
        let mut receiver = Fixture::new();
        let imported = receive(&mut receiver,pack);
        assert_eq!(imported["fileCount"],file_count);
        let p = receiver.store.projects_read("projects.list",&json!({})).unwrap()["projects"][0].clone();
        assert_ne!(p["id"],project["id"]);
        assert_eq!(p["goal"], "");
        let list = receiver.store.boards_read("boards.list",&json!({"projectId":p["id"]})).unwrap();
        let bid = &list["boards"][0]["id"];
        assert_ne!(bid,&board["id"]);
        let local = receiver.store.boards_read("boards.get",&json!({"boardId":bid})).unwrap()["board"].clone();
        assert_eq!(local["version"],1);
        assert_eq!(local["nodes"].as_object().unwrap().len(),4);
        assert_eq!(local["edges"].as_object().unwrap().len(),1);
        assert!(local["nodes"]["note"]["parentId"].is_null());
        let current_id = &local["nodes"]["original"]["content"]["referenceId"];
        let excerpt_id = &local["nodes"]["excerpt"]["content"]["referenceId"];
        let missing_id = local["nodes"]["deleted"]["content"]["referenceId"].as_str().unwrap();
        assert_ne!(current_id,&original["id"]);
        assert_ne!(excerpt_id,&excerpt["id"]);
        assert!(missing_id.starts_with("missing:"));
        let refs = receiver.store.evidence_read("evidence.list",&json!({"projectId":p["id"]})).unwrap();
        assert_eq!(refs["total"],2);
        let lookup = |id| refs["refs"].as_array().unwrap().iter().find(|r| &r["id"] == id).unwrap();
        let rebound = lookup(current_id);
        assert_eq!(rebound["fileId"], imported["ids"].get(0).unwrap_or(&Value::Null).clone());
        assert_eq!(rebound["validity"], if file_count == 1 { "current" } else { "unverifiable" });
        let stored = lookup(excerpt_id);
        assert!(stored["fileId"].is_null());
        assert_eq!(stored["body"]["rect"]["width"],0.3);
        let preview = receiver.store.boards_read("boards.exportPreview", &json!({"boardId":bid,"expectedVersion":1})).unwrap();
        assert_eq!(preview["manifest"]["sources"][missing_id]["status"],"referenceMissing");
        assert_eq!(preview["manifest"]["sources"][excerpt_id.as_str().unwrap()]["availability"],"sourceMissing");
        receiver.store.validate().unwrap();
    }

    let mut rollback = Fixture::new();
    rollback.store.conn.execute_batch("CREATE TEMP TRIGGER reject_imported_cards BEFORE INSERT ON board_nodes BEGIN SELECT RAISE(ABORT,'fixture'); END").unwrap();
    let info = transfer::preview(&with_file, &Control::default()).unwrap();
    assert!(rollback.store.import_package(&with_file,&rollback.files,info["fingerprint"].as_str().unwrap(),&Control::default()).is_err());
    for table in ["files","projects","evidence_refs","boards","board_nodes"] {
        assert_eq!(rollback.store.conn.query_row(&format!("SELECT count(*) FROM {table}"),[],|r|r.get::<_,i64>(0)).unwrap(),0);
    }
    assert_eq!(fs::read_dir(&rollback.files).unwrap().count(),0);
}
