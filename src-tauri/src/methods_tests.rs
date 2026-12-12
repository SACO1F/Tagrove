use super::*;
use serde_json::json;

fn step(id: &str) -> MethodStep {
    MethodStep {
        id: id.into(),
        title: format!("步骤 {id}"),
        instructions: "查看设计方案及其依据。".into(),
        required_inputs: vec![],
        checkpoint: None,
        example: None,
        expected_output: None,
        action: None,
    }
}

fn definition() -> MethodDefinition {
    MethodDefinition {
        title: "入口案例复核".into(),
        steps: vec![
            MethodStep {
                required_inputs: vec!["入口平面图".into(), "日照记录".into()],
                checkpoint: Some("核对是否记录了观察时段".into()),
                example: Some("西入口 15:00 有连续遮阴。".into()),
                expected_output: Some("写下观察和出处。".into()),
                action: Some(MethodAction::ReviewProjectMaterials),
                ..step("collect")
            },
            MethodStep {
                action: Some(MethodAction::CompareBranches),
                ..step("compare")
            },
        ],
    }
}

fn template() -> TemplateVersion {
    TemplateVersion::first("entry-review".into(), definition()).unwrap()
}

fn start(template: &TemplateVersion, project: &str, selection: &[&str]) -> Result<MethodRun> {
    let step_ids: Vec<_> = selection.iter().map(|id| (*id).to_owned()).collect();
    MethodRun::start(
        format!("run-{project}"),
        project.into(),
        template,
        &step_ids,
    )
}

fn result() -> StepResult {
    StepResult {
        checkpoint_confirmed: true,
        note: Some("已与图面复核。".into()),
        output: Some("西入口在 15:00 可停留，出处为现场记录。".into()),
    }
}

fn rejects(error: Result<impl std::fmt::Debug>, code: &str) {
    assert!(error.unwrap_err().contains(code));
}

#[test]
fn reusing_a_template_in_another_project_keeps_progress_independent() {
    let first = template();
    let mut north = start(&first, "north", &["compare", "collect"]).unwrap();
    let mut south = start(&first, "south", &["collect"]).unwrap();
    assert_eq!(north.selected_steps, ["collect", "compare"]);
    assert_ne!(north.project_id, south.project_id);
    assert_ne!(north.id, south.id);

    north.set_step_result(1, "collect", Some(result())).unwrap();
    assert!(south.results.is_empty());
    assert_eq!(south.revision, 1);
    assert!(!north.is_complete());
    south.set_step_result(1, "collect", Some(result())).unwrap();
    assert!(south.is_complete());
    assert!(!north.is_complete());
    north.set_step_result(2, "compare", Some(result())).unwrap();
    assert!(north.is_complete());
}

#[test]
fn new_version_leaves_prior_definition_and_completed_result_readable() {
    let first = template();
    let mut old = start(&first, "north", &["collect"]).unwrap();
    old.set_step_result(1, "collect", Some(result())).unwrap();
    let before = serde_json::to_value(&old).unwrap();

    let mut updated = definition();
    updated.steps.remove(0);
    let second = first.revise(1, updated).unwrap();
    assert_eq!(second.template_id, first.template_id);
    assert_eq!(second.version(), 2);
    assert_eq!(first.definition(), &definition());
    rejects(second.revise(1, definition()), "METHOD_CONFLICT");

    let new = start(&second, "south", &["compare"]).unwrap();
    rejects(start(&second, "south", &["collect"]), "METHOD_INVALID");
    assert_eq!(new.template.version(), 2);
    assert!(new.results.is_empty());
    assert_eq!(serde_json::to_value(&old).unwrap(), before);
    let restored: MethodRun = serde_json::from_value(before).unwrap();
    restored.validate().unwrap();
    assert!(restored.is_complete());
    assert_eq!(restored.template, first);
    assert_eq!(restored.results["collect"], result());
}

#[test]
fn a_checkpoint_and_output_gate_completion_without_advancing_on_error() {
    let mut run = start(&template(), "north", &["collect"]).unwrap();
    let before = run.clone();
    rejects(
        run.set_step_result(
            1,
            "collect",
            Some(StepResult {
                checkpoint_confirmed: false,
                ..result()
            }),
        ),
        "METHOD_INVALID",
    );
    for output in [None, Some("  \n".into())] {
        rejects(
            run.set_step_result(1, "collect", Some(StepResult { output, ..result() })),
            "METHOD_INVALID",
        );
    }
    assert_eq!(run, before);
    run.set_step_result(1, "collect", Some(result())).unwrap();
    assert!(run.is_complete());
}

#[test]
fn rejects_stale_edits_and_supports_retry_and_explicit_reopening() {
    let mut run = start(&template(), "north", &["collect"]).unwrap();
    run.set_step_result(1, "collect", Some(result())).unwrap();
    rejects(run.set_step_result(1, "collect", None), "METHOD_CONFLICT");
    run.set_step_result(2, "collect", Some(result())).unwrap();
    assert_eq!(run.revision, 2);
    assert!(run.is_complete());
    run.set_step_result(2, "collect", None).unwrap();
    run.set_step_result(3, "collect", None).unwrap();
    assert_eq!(run.revision, 3);
    assert!(!run.is_complete());
}

#[test]
fn rejects_duplicate_unknown_and_unselected_steps() {
    let template = template();
    for selection in [&[][..], &["collect", "collect"], &["collect", "unknown"]] {
        rejects(start(&template, "north", selection), "METHOD_INVALID");
    }
    let mut run = start(&template, "north", &["collect"]).unwrap();
    rejects(
        run.set_step_result(1, "compare", Some(result())),
        "METHOD_INVALID",
    );
    assert!(run.results.is_empty());
}

#[test]
fn detects_invalid_saved_runs_on_read() {
    let template = template();
    let complete = start(&template, "north", &["collect", "compare"]).unwrap();
    let mut invalid = complete.clone();
    invalid.selected_steps.reverse();
    rejects(invalid.validate(), "METHOD_INVALID");
    let mut subset = start(&template, "north", &["collect"]).unwrap();
    subset.results.insert("compare".into(), result());
    rejects(subset.validate(), "METHOD_INVALID");
    let raw = json!({
        "id": "run-north",
        "projectId": "",
        "revision": 0,
        "template": template,
        "selectedSteps": ["collect"],
        "results": {}
    });
    let invalid: MethodRun = serde_json::from_value(raw).unwrap();
    rejects(invalid.validate(), "METHOD_INVALID");
}

#[test]
fn only_declared_actions_decode_and_actions_carry_no_payload() {
    let template = template();
    let definition = serde_json::to_value(template.definition()).unwrap();
    assert_eq!(definition["steps"][0]["action"], "reviewProjectMaterials");
    for action in [
        json!("runCommand"),
        json!({"openResearchBoard": {"projectId":"another-project"}}),
    ] {
        let mut invalid = definition.clone();
        invalid["steps"][0]["action"] = action;
        assert!(serde_json::from_value::<MethodDefinition>(invalid).is_err());
    }
    let mut invalid = definition;
    invalid["steps"][0]["script"] = json!("echo unchecked");
    assert!(serde_json::from_value::<MethodDefinition>(invalid).is_err());
}

#[test]
fn validates_definition_limits_for_counts_text_and_aggregate_bytes() {
    let mut duplicate = definition();
    duplicate.steps[1].id = "collect".into();
    rejects(template().revise(1, duplicate), "METHOD_INVALID");

    let mut too_many = definition();
    too_many.steps = (0..=MAX_STEPS)
        .map(|n| step(&format!("step-{n}")))
        .collect();
    rejects(template().revise(1, too_many), "METHOD_LIMIT");

    let mut inputs = definition();
    inputs.steps[0].required_inputs.push(" 日照记录 ".into());
    rejects(template().revise(1, inputs), "METHOD_INVALID");

    let mut long = definition();
    long.steps[0].instructions = "字".repeat(MAX_TEXT_BYTES);
    rejects(template().revise(1, long), "METHOD_INVALID");

    let mut large = definition();
    large.steps = (0..MAX_STEPS)
        .map(|i| MethodStep {
            instructions: "\t".repeat(MAX_TEXT_BYTES - 1) + "x",
            ..step(&format!("step-{i}"))
        })
        .collect();
    rejects(template().revise(1, large), "METHOD_LIMIT");
}

#[test]
fn oversized_progress_keeps_all_existing_results_and_revision() {
    let step_ids: Vec<_> = (0..32).map(|n| format!("step-{n}")).collect();
    let template = TemplateVersion::first(
        "entry-review".into(),
        MethodDefinition {
            title: "入口案例复核".into(),
            steps: step_ids.iter().map(|id| step(id)).collect(),
        },
    )
    .unwrap();
    let mut run =
        MethodRun::start("run-north".into(), "north".into(), &template, &step_ids).unwrap();
    let large_result = StepResult {
        checkpoint_confirmed: false,
        note: Some("n".repeat(MAX_TEXT_BYTES)),
        output: Some("o".repeat(MAX_TEXT_BYTES)),
    };
    for (index, step) in step_ids.iter().take(15).enumerate() {
        run.set_step_result(index as u64 + 1, step, Some(large_result.clone()))
            .unwrap();
    }
    let before = run.clone();
    rejects(
        run.set_step_result(16, &step_ids[15], Some(large_result)),
        "METHOD_LIMIT",
    );
    assert_eq!(run, before);
}
