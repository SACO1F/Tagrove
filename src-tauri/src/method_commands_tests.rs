use super::*;
use crate::db::{self, CURRENT_SCHEMA_VERSION};
use std::{fs, path::Path};

fn project(store: &mut Store, name: &str) -> String {
    store
        .projects_mutate("projects.create", &json!({"name":name}))
        .unwrap()["project"]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn definition(title: &str) -> Value {
    json!({"title":title,"steps":[{
        "id":"review","title":"核对日照","instructions":"对照平面与现场记录",
        "requiredInputs":["入口平面"],"checkpoint":"确认观察时段",
        "expectedOutput":"记录判断依据","action":"reviewProjectMaterials"
    }]})
}

fn make_template(store: &mut Store) -> Value {
    store
        .method_command(
            "methods.templates.create",
            &json!({"definition":definition("复核入口")}),
        )
        .unwrap()["template"]
        .clone()
}

fn request(template: &Value, project: &str) -> Value {
    json!({"projectId":project,"templateId":template["templateId"],"version":template["version"],"selectedSteps":["review"]})
}

fn start(store: &mut Store, template: &Value, project: &str) -> Value {
    store
        .method_command("methods.runs.start", &request(template, project))
        .unwrap()["run"]
        .clone()
}

fn scope(run: &Value) -> Value {
    json!({"projectId":run["projectId"],"runId":run["id"]})
}

fn completion(run: &Value) -> Value {
    json!({"projectId":run["projectId"],"runId":run["id"],"expectedRevision":run["revision"],"stepId":"review",
        "change":{"kind":"complete","result":{"checkpointConfirmed":true,"output":"记录 15:00 日照图","note":"已核对出处"}}
    })
}

fn reject(store: &mut Store, action: &str, input: &Value, code: &str) {
    let error = store.method_command(action, input).unwrap_err();
    assert!(error.starts_with(&format!("{code}:")), "{error}");
}

fn schema(conn: &Connection) -> i64 {
    conn.pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap()
}

fn to_schema_21(store: &Store) {
    storage::drop_schema(&store.conn);
    store.conn.pragma_update(None, "user_version", 21).unwrap();
    db::validate_database(&store.conn).unwrap();
}

#[test]
fn independent_projects_and_versioned_progress_survive_backup_and_restart() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("source");
    let receiver = temp.path().join("receiver");
    let backup = temp.path().join("methods.sqtagbackup");
    let mut first = Store::open(&root).unwrap();
    let a = project(&mut first, "入口甲");
    let b = project(&mut first, "入口乙");
    let template = make_template(&mut first);
    let run_a = start(&mut first, &template, &a);
    let run_b = start(&mut first, &template, &b);
    let completed = first
        .method_command("methods.runs.setStepResult", &completion(&run_a))
        .unwrap();
    assert_eq!(completed["complete"], true);
    let version2 = first.method_command("methods.templates.revise", &json!({
        "templateId":template["templateId"],"expectedVersion":1,"definition":definition("修订后的清单")
    })).unwrap()["template"].clone();
    assert_eq!(version2["version"], 2);
    let new_run = start(&mut first, &version2, &b);
    assert_eq!(new_run["template"]["version"], 2);
    assert_eq!(
        first
            .method_command(
                "methods.templates.get",
                &json!({"templateId":template["templateId"],"version":1})
            )
            .unwrap()["template"],
        template
    );
    let list = first
        .method_command("methods.templates.list", &json!({}))
        .unwrap();
    assert_eq!(list["templates"][0]["title"], "修订后的清单");
    assert_eq!(list["templates"].as_array().unwrap().len(), 1);
    first.export_backup(&backup).unwrap();
    drop(first);

    let mut restored = Store::open(&receiver).unwrap();
    restored.restore_backup(&backup).unwrap();
    drop(restored);
    let mut restored = Store::open(&receiver).unwrap();
    assert_eq!(
        restored
            .method_command("methods.runs.get", &scope(&run_a))
            .unwrap(),
        completed
    );
    assert_eq!(
        restored
            .method_command("methods.runs.get", &scope(&run_b))
            .unwrap()["run"],
        run_b
    );
    let list = restored
        .method_command("methods.runs.list", &json!({"projectId":a}))
        .unwrap();
    assert_eq!(list["runs"].as_array().unwrap().len(), 1);
    assert_eq!(list["runs"][0]["id"], run_a["id"]);
    assert_eq!(list["runs"][0]["title"], "复核入口");
    assert_eq!(list["runs"][0]["completedStepCount"], 1);
    assert_eq!(list["runs"][0]["templateVersion"], 1);
    assert_eq!(list["more"], false);
}

#[test]
fn crossed_project_ids_and_archived_writes_are_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let mut store = Store::open(temp.path()).unwrap();
    let a = project(&mut store, "入口甲");
    let b = project(&mut store, "入口乙");
    let template = make_template(&mut store);
    let run = start(&mut store, &template, &a);
    let mut wrong = scope(&run);
    wrong["projectId"] = json!(b);
    reject(&mut store, "methods.runs.get", &wrong, "METHOD_NOT_FOUND");
    let mut write = completion(&run);
    write["projectId"] = wrong["projectId"].clone();
    reject(
        &mut store,
        "methods.runs.setStepResult",
        &write,
        "METHOD_NOT_FOUND",
    );
    reject(
        &mut store,
        "methods.runs.start",
        &request(&template, "missing"),
        "METHOD_SCOPE",
    );

    store
        .projects_mutate(
            "projects.update",
            &json!({
                "id":a,"expectedVersion":1,"name":"入口甲","goal":"","state":"archived"
            }),
        )
        .unwrap();
    reject(
        &mut store,
        "methods.runs.setStepResult",
        &completion(&run),
        "METHOD_ARCHIVED",
    );
    reject(
        &mut store,
        "methods.runs.start",
        &request(&template, &a),
        "METHOD_ARCHIVED",
    );
    assert_eq!(
        store
            .method_command("methods.runs.get", &scope(&run))
            .unwrap()["run"],
        run
    );
    assert_eq!(
        store
            .method_command("methods.runs.list", &json!({"projectId":a}))
            .unwrap()["runs"][0]["id"],
        run["id"]
    );
}

#[test]
fn separate_connections_detect_stale_versions_and_reopen_is_explicit() {
    let temp = tempfile::tempdir().unwrap();
    let mut first = Store::open(temp.path()).unwrap();
    let project = project(&mut first, "入口");
    let template = make_template(&mut first);
    let run = start(&mut first, &template, &project);
    let mut second = Store::open(temp.path()).unwrap();
    let revise = json!({"templateId":template["templateId"],"expectedVersion":1,"definition":definition("修订")});
    first
        .method_command("methods.templates.revise", &revise)
        .unwrap();
    reject(
        &mut second,
        "methods.templates.revise",
        &revise,
        "METHOD_CONFLICT",
    );
    assert!(second
        .conn
        .execute(
            "UPDATE method_template_versions SET snapshot_json=snapshot_json",
            []
        )
        .is_err());

    let request = completion(&run);
    let complete = first
        .method_command("methods.runs.setStepResult", &request)
        .unwrap();
    reject(
        &mut second,
        "methods.runs.setStepResult",
        &request,
        "METHOD_CONFLICT",
    );
    let mut reopen = request;
    reopen["expectedRevision"] = json!(2);
    reopen.as_object_mut().unwrap().remove("change");
    reject(
        &mut second,
        "methods.runs.setStepResult",
        &reopen,
        "INVALID_INPUT",
    );
    assert_eq!(
        second
            .method_command("methods.runs.get", &scope(&run))
            .unwrap(),
        complete
    );
    reopen["change"] = json!({"kind":"reopen"});
    let reopened = second
        .method_command("methods.runs.setStepResult", &reopen)
        .unwrap();
    assert_eq!(reopened["run"]["results"], json!({}));
    assert_eq!(reopened["run"]["revision"], 3);
}

#[test]
fn schema_21_upgrade_protects_existing_projects_and_accepts_legacy_backups() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("library");
    let backup = temp.path().join("schema21.sqtagbackup");
    let mut store = Store::open(&root).unwrap();
    let project = project(&mut store, "已有项目");
    to_schema_21(&store);
    store.export_backup(&backup).unwrap();
    drop(store);

    let mut upgraded = Store::open(&root).unwrap();
    assert_eq!(schema(&upgraded.conn), CURRENT_SCHEMA_VERSION);
    let saved = fs::read_dir(root.join("backups"))
        .unwrap()
        .flatten()
        .find(|file| {
            file.file_name()
                .to_string_lossy()
                .starts_with("before-methods-schema-v21-")
        })
        .unwrap();
    let legacy =
        Connection::open_with_flags(saved.path(), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    assert_eq!(schema(&legacy), 21);
    db::validate_database(&legacy).unwrap();
    assert_eq!(
        crate::projects::project(&legacy, &project).unwrap()["name"],
        "已有项目"
    );

    upgraded.restore_backup(Path::new(&backup)).unwrap();
    assert_eq!(schema(&upgraded.conn), CURRENT_SCHEMA_VERSION);
    assert_eq!(
        upgraded
            .method_command("methods.runs.list", &json!({"projectId":project}))
            .unwrap()["runs"],
        json!([])
    );
}

#[test]
fn failed_protection_and_mismatched_backup_snapshots_are_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("library");
    let mut store = Store::open(&root).unwrap();
    to_schema_21(&store);
    let blocked = temp.path().join("blocked");
    fs::write(&blocked, b"no directory").unwrap();
    assert!(storage::migrate(&store.conn, Some(&blocked)).is_err());
    assert_eq!(schema(&store.conn), 21);
    storage::validate_legacy(&store.conn).unwrap();
    storage::migrate(&store.conn, Some(&root)).unwrap();

    let project = project(&mut store, "入口");
    let template = make_template(&mut store);
    let run = start(&mut store, &template, &project);
    store.conn.pragma_update(None, "user_version", 21).unwrap();
    assert!(db::validate_database(&store.conn)
        .unwrap_err()
        .contains("方法结构与声明版本不一致"));
    store.conn.pragma_update(None, "user_version", 22).unwrap();
    store.conn.execute(
        "UPDATE method_runs SET snapshot_json=json_set(snapshot_json,'$.template.definition.title','别的清单') WHERE id=?",
        [run["id"].as_str().unwrap()],
    ).unwrap();
    assert!(db::validate_database(&store.conn)
        .unwrap_err()
        .contains("模板快照不一致"));
    assert!(store
        .export_backup(&temp.path().join("corrupt.sqtagbackup"))
        .is_err());
}
