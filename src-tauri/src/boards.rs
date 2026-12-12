//! Research-board mutation planner, used by the transactional boards_store commands.
use crate::model::{err, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const MAX_VERSION: u64 = 9_007_199_254_740_991;
const MAX_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_NODES: usize = 500;
pub(crate) const MAX_EDGES: usize = 750;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Content {
    Text {
        text: String,
    },
    Reference {
        #[serde(rename = "referenceId")]
        reference_id: String,
    },
    Group {
        title: String,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Node {
    pub id: String,
    pub version: u64,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub parent_id: Option<String>,
    pub content: Content,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Relation {
    Related,
    Supports,
    Contrasts,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Edge {
    pub id: String,
    pub version: u64,
    pub source: String,
    pub target: String,
    pub relation: Relation,
    pub label: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Snapshot {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub version: u64,
    pub nodes: BTreeMap<String, Node>,
    pub edges: BTreeMap<String, Edge>,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
enum Change {
    PutNode {
        #[serde(rename = "expectedVersion")]
        expected_version: u64,
        node: Node,
    },
    RemoveNode {
        id: String,
        #[serde(rename = "expectedVersion")]
        expected_version: u64,
    },
    PutEdge {
        #[serde(rename = "expectedVersion")]
        expected_version: u64,
        edge: Edge,
    },
    RemoveEdge {
        id: String,
        #[serde(rename = "expectedVersion")]
        expected_version: u64,
    },
    Rename {
        title: String,
    },
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    board_id: String,
    expected_version: u64,
    changes: Vec<Change>,
}

fn invalid(message: &str) -> String {
    err("BOARD_INVALID", message)
}
pub(crate) fn id(value: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 128
        || value.trim() != value
        || value.chars().any(char::is_control)
    {
        return Err(invalid("标识无效"));
    }
    Ok(())
}
pub(crate) fn text(value: &str, bytes: usize) -> Result<()> {
    if value.len() > bytes || value.contains('\0') {
        return Err(invalid("文字超限或包含空字符"));
    }
    Ok(())
}
pub(crate) fn title(value: &str) -> Result<()> {
    text(value, 480)?;
    if value.trim().is_empty() || value.chars().count() > 120 {
        return Err(invalid("标题需为1至120字符"));
    }
    Ok(())
}
pub(crate) fn version(value: u64) -> Result<()> {
    if value == 0 || value > MAX_VERSION {
        return Err(invalid("版本无效"));
    }
    Ok(())
}
pub(crate) fn validate_node_source(old: &Node, new: &Node) -> Result<()> {
    if std::mem::discriminant(&old.content) != std::mem::discriminant(&new.content)
        || matches!((&old.content, &new.content), (Content::Reference { reference_id: a }, Content::Reference { reference_id: b }) if a != b)
    {
        return Err(err("BOARD_SOURCE", "卡片类型或来源变化需明确创建新卡片"));
    }
    Ok(())
}
fn advance(actual: u64, expected: u64) -> Result<u64> {
    if actual != expected {
        return Err(err("BOARD_CONFLICT", "研究板或卡片版本已变化，请重新读取"));
    }
    if actual >= MAX_VERSION {
        return Err(invalid("版本已达上限"));
    }
    Ok(actual + 1)
}
impl Snapshot {
    pub(crate) fn select_cards(&mut self, node_ids: &[String]) -> Result<BTreeSet<String>> {
        if node_ids.is_empty() || node_ids.len() > MAX_NODES {
            return Err(err("INVALID_INPUT", "请选择 1 至 500 张当前研究板卡片"));
        }
        let selected: BTreeSet<_> = node_ids.iter().cloned().collect();
        if selected.len() != node_ids.len()
            || selected.iter().any(|id| !self.nodes.contains_key(id))
        {
            return Err(err("INVALID_INPUT", "选中的研究板卡片不存在或重复"));
        }
        self.nodes.retain(|id, _| selected.contains(id));
        for node in self.nodes.values_mut() {
            if node
                .parent_id
                .as_ref()
                .is_some_and(|id| !selected.contains(id))
            {
                node.parent_id = None;
            }
        }
        self.edges
            .retain(|_, edge| selected.contains(&edge.source) && selected.contains(&edge.target));
        Ok(selected)
    }

    pub(crate) fn empty(board_id: String, project_id: String, name: String) -> Result<Self> {
        let board = Self {
            id: board_id,
            project_id,
            title: name,
            version: 1,
            nodes: BTreeMap::new(),
            edges: BTreeMap::new(),
        };
        board.validate()?;
        Ok(board)
    }
    pub(crate) fn validate(&self) -> Result<()> {
        id(&self.id)?;
        id(&self.project_id)?;
        title(&self.title)?;
        version(self.version)?;
        if self.nodes.len() > MAX_NODES || self.edges.len() > MAX_EDGES {
            return Err(invalid("研究板数量超限"));
        }
        for (key, n) in &self.nodes {
            id(&n.id)?;
            version(n.version)?;
            if key != &n.id
                || !n.x.is_finite()
                || !n.y.is_finite()
                || n.x.abs() > 1_000_000.
                || n.y.abs() > 1_000_000.
                || !n.width.is_finite()
                || !n.height.is_finite()
                || !(32. ..=4096.).contains(&n.width)
                || !(32. ..=4096.).contains(&n.height)
            {
                return Err(invalid("卡片坐标或尺寸无效"));
            }
            match &n.content {
                Content::Text { text: v } => text(v, 16 * 1024)?,
                Content::Reference { reference_id } => id(reference_id)?,
                Content::Group { title: v } => title(v)?,
            }
            let mut visited = BTreeSet::new();
            visited.insert(n.id.as_str());
            let mut parent = n.parent_id.as_deref();
            while let Some(p) = parent {
                if !visited.insert(p) {
                    return Err(invalid("分组不可循环包含"));
                }
                let group = self.nodes.get(p).ok_or_else(|| invalid("分组不存在"))?;
                if !matches!(group.content, Content::Group { .. }) {
                    return Err(invalid("父卡片不是分组"));
                }
                parent = group.parent_id.as_deref();
            }
        }
        for (key, e) in &self.edges {
            id(&e.id)?;
            version(e.version)?;
            text(&e.label, 1024)?;
            if key != &e.id
                || e.source == e.target
                || !self.nodes.contains_key(&e.source)
                || !self.nodes.contains_key(&e.target)
            {
                return Err(invalid("连线端点无效"));
            }
        }
        if serde_json::to_vec(self)
            .map_err(|_| invalid("研究板无法序列化"))?
            .len()
            > MAX_BYTES
        {
            return Err(invalid("研究板内容超限"));
        }
        Ok(())
    }
}

/// Returns a validated replacement without changing the original. The future storage
/// transaction must recheck board version and persist this plan with its operation record.
/// Existing references may become unavailable: moves must not silently rebind them.
pub(crate) fn plan(
    before: &Snapshot,
    input: &[u8],
    mut reference_in_project: impl FnMut(&str, &str) -> Result<()>,
) -> Result<Snapshot> {
    if input.len() > MAX_BYTES {
        return Err(invalid("变更请求超限"));
    }
    before.validate()?;
    let request: Request =
        serde_json::from_slice(input).map_err(|_| invalid("变更请求格式无效"))?;
    if request.board_id != before.id {
        return Err(err("BOARD_SCOPE", "研究板不匹配"));
    }
    let next_version = advance(before.version, request.expected_version)?;
    if request.changes.is_empty() || request.changes.len() > 1000 {
        return Err(invalid("变更数量无效"));
    }
    let mut after = before.clone();
    let mut touched = BTreeSet::new();
    for change in request.changes {
        let target = match &change {
            Change::PutNode { node, .. } => format!("node:{}", node.id),
            Change::RemoveNode { id, .. } => format!("node:{id}"),
            Change::PutEdge { edge, .. } => format!("edge:{}", edge.id),
            Change::RemoveEdge { id, .. } => format!("edge:{id}"),
            Change::Rename { .. } => "title".to_owned(),
        };
        if !touched.insert(target) {
            return Err(invalid("同一对象不可在一次请求中重复修改"));
        }
        match change {
            Change::PutNode {
                expected_version,
                mut node,
            } => {
                let old = before.nodes.get(&node.id);
                let actual = old.map_or(0, |n| n.version);
                let next = advance(actual, expected_version)?;
                if node.version != next {
                    return Err(invalid("卡片新版本不匹配"));
                }
                match old {
                    Some(old) => validate_node_source(old, &node)?,
                    None => {
                        if let Content::Reference { reference_id } = &node.content {
                            reference_in_project(&before.project_id, reference_id)?;
                        }
                    }
                }
                node.version = next;
                after.nodes.insert(node.id.clone(), node);
            }
            Change::RemoveNode {
                id,
                expected_version,
            } => {
                let old = before
                    .nodes
                    .get(&id)
                    .ok_or_else(|| invalid("待删除卡片不存在"))?;
                advance(old.version, expected_version)?;
                after.nodes.remove(&id);
            }
            Change::PutEdge {
                expected_version,
                edge,
            } => {
                let next = advance(
                    before.edges.get(&edge.id).map_or(0, |e| e.version),
                    expected_version,
                )?;
                if edge.version != next {
                    return Err(invalid("连线新版本不匹配"));
                }
                after.edges.insert(edge.id.clone(), edge);
            }
            Change::RemoveEdge {
                id,
                expected_version,
            } => {
                let old = before
                    .edges
                    .get(&id)
                    .ok_or_else(|| invalid("待删除连线不存在"))?;
                advance(old.version, expected_version)?;
                after.edges.remove(&id);
            }
            Change::Rename { title } => after.title = title,
        }
    }
    after.version = next_version;
    after.validate()?;
    Ok(after)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    fn board() -> Snapshot {
        Snapshot::empty("board".into(), "project".into(), "比较依据".into()).unwrap()
    }
    fn node(name: &str) -> Value {
        json!({"id":name,"version":1,"x":0,"y":0,"width":240,"height":160,"parentId":null,"content":{"kind":"text","text":"备注"}})
    }
    fn apply(b: &Snapshot, changes: Value) -> Result<Snapshot> {
        plan(
            b,
            &serde_json::to_vec(
                &json!({"boardId":b.id,"expectedVersion":b.version,"changes":changes}),
            )
            .unwrap(),
            |_, _| Ok(()),
        )
    }
    fn put(n: Value) -> Value {
        json!({"op":"putNode","expectedVersion":0,"node":n})
    }
    #[test]
    fn atomic_incremental_changes_and_snapshot_roundtrip_preserve_versions() {
        let b = board();
        let first = apply(&b, json!([put(node("a")), put(node("b"))])).unwrap();
        assert_eq!(b.nodes.len(), 0);
        assert_eq!(first.version, 2);
        let mut moved = serde_json::to_value(&first.nodes["a"]).unwrap();
        moved["version"] = json!(2);
        moved["x"] = json!(-120);
        let next=apply(&first,json!([{"op":"putNode","expectedVersion":1,"node":moved},{"op":"rename","title":"新的标题"}])).unwrap();
        assert_eq!(next.nodes["a"].version, 2);
        assert_eq!(next.nodes["b"].version, 1);
        assert_eq!(next.version, 3);
        let reloaded: Snapshot =
            serde_json::from_slice(&serde_json::to_vec(&next).unwrap()).unwrap();
        reloaded.validate().unwrap();
        assert_eq!(reloaded, next);
    }
    #[test]
    fn stale_window_and_entity_versions_never_modify_the_original() {
        let b = apply(&board(), json!([put(node("a"))])).unwrap();
        let old = b.clone();
        let input = json!({"boardId":"board","expectedVersion":1,"changes":[{"op":"rename","title":"旧窗口"}]});
        assert!(
            plan(&b, &serde_json::to_vec(&input).unwrap(), |_, _| Ok(()))
                .unwrap_err()
                .starts_with("BOARD_CONFLICT")
        );
        assert!(apply(
            &b,
            json!([{"op":"removeNode","id":"a","expectedVersion":2}])
        )
        .unwrap_err()
        .starts_with("BOARD_CONFLICT"));
        assert_eq!(b, old);
    }
    #[test]
    fn failed_batch_and_duplicate_mutations_are_atomic() {
        let b = board();
        let mut invalid = node("bad");
        invalid["width"] = json!(0);
        assert!(apply(&b, json!([put(node("good")), put(invalid)])).is_err());
        assert!(b.nodes.is_empty());
        assert!(apply(&b, json!([put(node("a")), put(node("a"))])).is_err());
    }
    #[test]
    fn groups_and_edges_cannot_dangle_or_form_parent_cycles() {
        let mut g = node("g");
        g["content"] = json!({"kind":"group","title":"组"});
        let mut child = node("a");
        child["parentId"] = json!("g");
        let b = apply(&board(), json!([put(g.clone()), put(child)])).unwrap();
        assert!(apply(
            &b,
            json!([{"op":"removeNode","id":"g","expectedVersion":1}])
        )
        .is_err());
        g["parentId"] = json!("g");
        assert!(apply(&board(), json!([put(g)])).is_err());
        let edge = json!({"op":"putEdge","expectedVersion":0,"edge":{"id":"e","version":1,"source":"g","target":"a","relation":"supports","label":"支持"}});
        let b = apply(&b, json!([edge])).unwrap();
        assert!(apply(
            &b,
            json!([{"op":"removeNode","id":"a","expectedVersion":1}])
        )
        .is_err());
        let done=apply(&b,json!([{"op":"removeNode","id":"a","expectedVersion":1},{"op":"removeEdge","id":"e","expectedVersion":1}])).unwrap();
        assert!(done.edges.is_empty());
    }
    #[test]
    fn reference_creation_checks_scope_but_missing_existing_sources_can_move() {
        let mut n = node("r");
        n["content"] = json!({"kind":"reference","referenceId":"ref"});
        let request = json!({"boardId":"board","expectedVersion":1,"changes":[put(n)]});
        let input = serde_json::to_vec(&request).unwrap();
        assert!(plan(&board(), &input, |p, r| {
            assert_eq!((p, r), ("project", "ref"));
            Err(err("BOARD_SCOPE", "异项目引用"))
        })
        .is_err());
        let b = plan(&board(), &input, |_, _| Ok(())).unwrap();
        let mut moved = serde_json::to_value(&b.nodes["r"]).unwrap();
        moved["version"] = json!(2);
        moved["x"] = json!(10);
        let req = json!({"boardId":"board","expectedVersion":2,"changes":[{"op":"putNode","expectedVersion":1,"node":moved}]});
        assert!(plan(&b, &serde_json::to_vec(&req).unwrap(), |_, _| panic!(
            "existing missing source must remain a placeholder"
        ))
        .is_ok());
        moved["content"]["referenceId"] = json!("replacement");
        assert!(apply(
            &b,
            json!([{"op":"putNode","expectedVersion":1,"node":moved}])
        )
        .unwrap_err()
        .starts_with("BOARD_SOURCE"));
    }
    #[test]
    fn strict_payload_geometry_text_and_version_limits_are_enforced() {
        let b = board();
        for field in ["path", "sql", "projectId"] {
            let mut request = json!({"boardId":"board","expectedVersion":1,"changes":[{"op":"rename","title":"ok"}]});
            request[field] = json!("unexpected");
            assert!(plan(&b, &serde_json::to_vec(&request).unwrap(), |_, _| Ok(())).is_err());
        }
        let mut n = node("a");
        n["content"]["text"] = json!("字".repeat(6000));
        assert!(apply(&b, json!([put(n)])).is_err());
        for value in [json!(-1), json!(0), json!(MAX_VERSION + 1)] {
            let mut n = node("a");
            n["version"] = value;
            assert!(apply(&b, json!([put(n)])).is_err());
        }
        let mut bad = b.clone();
        let mut n: Node = serde_json::from_value(node("a")).unwrap();
        n.x = f64::NAN;
        bad.nodes.insert("a".into(), n);
        assert!(bad.validate().is_err());
        assert!(plan(&b, &vec![b' '; MAX_BYTES + 1], |_, _| Ok(())).is_err());
    }
    #[test]
    fn hundred_nodes_and_hundred_fifty_edges_validate_without_source_payloads() {
        let nodes: Vec<Value> = (0..100).map(|i| put(node(&format!("n{i}")))).collect();
        let b = apply(&board(), json!(nodes)).unwrap();
        let edges:Vec<Value>=(0..150).map(|i|json!({"op":"putEdge","expectedVersion":0,"edge":{"id":format!("e{i}"),"version":1,"source":format!("n{}",i%100),"target":format!("n{}",(i+1)%100),"relation":"related","label":""}})).collect();
        let next = apply(&b, json!(edges)).unwrap();
        assert_eq!((next.nodes.len(), next.edges.len()), (100, 150));
        let overflow: Vec<Value> = (0..501).map(|i| put(node(&format!("n{i}")))).collect();
        assert!(apply(&board(), json!(overflow)).is_err());
    }

    #[test]
    fn long_parent_cycles_edge_capacity_and_total_bytes_are_bounded() {
        let mut a = node("a");
        a["content"] = json!({"kind":"group","title":"a"});
        a["parentId"] = json!("b");
        let mut b = node("b");
        b["content"] = json!({"kind":"group","title":"b"});
        b["parentId"] = json!("a");
        assert!(apply(&board(), json!([put(a), put(b)])).is_err());
        let base = apply(&board(), json!([put(node("a")), put(node("b"))])).unwrap();
        let edges:Vec<Value>=(0..751).map(|i|json!({"op":"putEdge","expectedVersion":0,"edge":{"id":format!("e{i}"),"version":1,"source":"a","target":"b","relation":"related","label":""}})).collect();
        assert!(apply(&base, json!(edges)).is_err());
        let mut large = board();
        for i in 0..70 {
            let mut n: Node = serde_json::from_value(node(&format!("n{i}"))).unwrap();
            n.content = Content::Text {
                text: "a".repeat(16 * 1024),
            };
            large.nodes.insert(n.id.clone(), n);
        }
        assert!(large.validate().is_err());
    }
}
