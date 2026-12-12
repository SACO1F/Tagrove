//! Versioned method checklists and project-local progress.
//! The storage layer verifies project ownership and checks versions in the write transaction.
use crate::{
    boards,
    model::{err, Result},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[path = "method_commands.rs"]
mod commands;
#[path = "method_storage.rs"]
pub(crate) mod storage;

const MAX_STEPS: usize = 64;
const MAX_INPUTS: usize = 8;
const MAX_TEXT_BYTES: usize = 4096;
const MAX_DEFINITION_BYTES: usize = 128 * 1024;
const MAX_RESULTS_BYTES: usize = 128 * 1024;

/// Optional navigation offered in the current project when a user selects it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum MethodAction {
    ReviewProjectMaterials,
    OpenResearchBoard,
    CompareBranches,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct MethodStep {
    pub id: String,
    pub title: String,
    pub instructions: String,
    pub required_inputs: Vec<String>,
    pub checkpoint: Option<String>,
    pub example: Option<String>,
    pub expected_output: Option<String>,
    pub action: Option<MethodAction>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct MethodDefinition {
    pub title: String,
    pub steps: Vec<MethodStep>,
}

impl MethodDefinition {
    fn validate(&self) -> Result<()> {
        title(&self.title)?;
        if !(1..=MAX_STEPS).contains(&self.steps.len()) {
            return Err(err("METHOD_LIMIT", "模板须包含 1 至 64 个步骤"));
        }
        let mut step_ids = BTreeSet::new();
        for step in &self.steps {
            id(&step.id)?;
            if !step_ids.insert(&step.id) {
                return Err(invalid("步骤标识重复"));
            }
            title(&step.title)?;
            text(&step.instructions)?;
            if step.required_inputs.len() > MAX_INPUTS {
                return Err(err("METHOD_LIMIT", "每步最多 8 项所需输入"));
            }
            let mut inputs = BTreeSet::new();
            for input in &step.required_inputs {
                title(input)?;
                if !inputs.insert(input.trim()) {
                    return Err(invalid("同一步骤的所需输入重复"));
                }
            }
            for value in [&step.checkpoint, &step.example, &step.expected_output]
                .into_iter()
                .flatten()
            {
                text(value)?;
            }
        }
        check_bytes(self, MAX_DEFINITION_BYTES, "模板内容超限")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct TemplateVersion {
    template_id: String,
    version: u64,
    definition: MethodDefinition,
}

impl TemplateVersion {
    pub(crate) fn first(template_id: String, definition: MethodDefinition) -> Result<Self> {
        let first = Self {
            template_id,
            version: 1,
            definition,
        };
        first.validate()?;
        Ok(first)
    }

    pub(crate) fn revise(
        &self,
        expected_version: u64,
        definition: MethodDefinition,
    ) -> Result<Self> {
        check_version(self.version, expected_version)?;
        let next = Self {
            template_id: self.template_id.clone(),
            version: next_version(self.version)?,
            definition,
        };
        next.validate()?;
        Ok(next)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        id(&self.template_id)?;
        version(self.version)?;
        self.definition.validate()
    }

    pub(crate) fn definition(&self) -> &MethodDefinition {
        &self.definition
    }

    pub(crate) fn template_id(&self) -> &str {
        &self.template_id
    }

    pub(crate) fn version(&self) -> u64 {
        self.version
    }
}

/// A completed step records a human confirmation and any written result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct StepResult {
    pub checkpoint_confirmed: bool,
    pub note: Option<String>,
    pub output: Option<String>,
}

impl StepResult {
    fn validate(&self, step: &MethodStep) -> Result<()> {
        if step.checkpoint.is_some() && !self.checkpoint_confirmed {
            return Err(invalid("请确认人工检查点后再完成步骤"));
        }
        if step.expected_output.is_some() && self.output.is_none() {
            return Err(invalid("请填写步骤输出"));
        }
        for value in [&self.note, &self.output].into_iter().flatten() {
            text(value)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct MethodRun {
    id: String,
    project_id: String,
    revision: u64,
    template: TemplateVersion,
    selected_steps: Vec<String>,
    results: BTreeMap<String, StepResult>,
}

impl MethodRun {
    pub(crate) fn start(
        run_id: String,
        project_id: String,
        template: &TemplateVersion,
        selected_steps: &[String],
    ) -> Result<Self> {
        id(&run_id)?;
        id(&project_id)?;
        template.validate()?;
        Ok(Self {
            id: run_id,
            project_id,
            revision: 1,
            template: template.clone(),
            selected_steps: ordered_selection(template.definition(), selected_steps)?,
            results: BTreeMap::new(),
        })
    }

    pub(crate) fn validate(&self) -> Result<()> {
        id(&self.id)?;
        id(&self.project_id)?;
        version(self.revision)?;
        self.template.validate()?;
        if self.selected_steps
            != ordered_selection(self.template.definition(), &self.selected_steps)?
        {
            return Err(invalid("运行实例的步骤顺序与模板版本不一致"));
        }
        for (step_id, result) in &self.results {
            result.validate(self.selected_step(step_id)?)?;
        }
        check_bytes(&self.results, MAX_RESULTS_BYTES, "步骤结果内容超限")
    }

    pub(crate) fn is_complete(&self) -> bool {
        self.selected_steps
            .iter()
            .all(|id| self.results.contains_key(id))
    }

    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn project_id(&self) -> &str {
        &self.project_id
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn template(&self) -> &TemplateVersion {
        &self.template
    }

    pub(crate) fn set_step_result(
        &mut self,
        expected_revision: u64,
        step_id: &str,
        result: Option<StepResult>,
    ) -> Result<()> {
        check_version(self.revision, expected_revision)?;
        let step = self.selected_step(step_id)?;
        if let Some(result) = &result {
            result.validate(step)?;
        }
        if self.results.get(step_id) == result.as_ref() {
            return Ok(());
        }
        let revision = next_version(self.revision)?;
        let mut results = self.results.clone();
        match result {
            Some(result) => results.insert(step_id.to_owned(), result),
            None => results.remove(step_id),
        };
        check_bytes(&results, MAX_RESULTS_BYTES, "步骤结果内容超限")?;
        self.results = results;
        self.revision = revision;
        Ok(())
    }

    fn selected_step(&self, step_id: &str) -> Result<&MethodStep> {
        self.template
            .definition()
            .steps
            .iter()
            .find(|step| step.id == step_id)
            .filter(|_| self.selected_steps.iter().any(|id| id == step_id))
            .ok_or_else(|| invalid("步骤不属于此运行实例"))
    }
}

fn ordered_selection(definition: &MethodDefinition, step_ids: &[String]) -> Result<Vec<String>> {
    if step_ids.is_empty() || step_ids.len() > definition.steps.len() {
        return Err(invalid("请选择至少一个有效步骤"));
    }
    let selection: BTreeSet<_> = step_ids.iter().collect();
    let ordered: Vec<_> = definition
        .steps
        .iter()
        .filter(|step| selection.contains(&step.id))
        .map(|step| step.id.clone())
        .collect();
    if ordered.len() != step_ids.len() {
        return Err(invalid("所选步骤重复或不属于模板版本"));
    }
    Ok(ordered)
}

fn invalid(message: &str) -> String {
    err("METHOD_INVALID", message)
}

fn id(value: &str) -> Result<()> {
    boards::id(value).map_err(|_| invalid("标识无效"))
}

fn version(value: u64) -> Result<()> {
    boards::version(value).map_err(|_| invalid("版本无效"))
}

fn check_version(actual: u64, expected: u64) -> Result<()> {
    if actual != expected {
        return Err(err("METHOD_CONFLICT", "模板或运行实例已变化，请重新读取"));
    }
    Ok(())
}

fn next_version(actual: u64) -> Result<u64> {
    let next = actual
        .checked_add(1)
        .ok_or_else(|| invalid("版本已达上限"))?;
    version(next)?;
    Ok(next)
}

fn title(value: &str) -> Result<()> {
    boards::title(value).map_err(|_| invalid("名称需为 1 至 120 个字符"))
}

fn text(value: &str) -> Result<()> {
    if value.trim().is_empty() || boards::text(value, MAX_TEXT_BYTES).is_err() {
        return Err(invalid("请填写有效文字"));
    }
    Ok(())
}

fn check_bytes(value: &impl Serialize, limit: usize, message: &str) -> Result<()> {
    let encoded = serde_json::to_vec(value).map_err(|_| invalid("方法记录无法保存"))?;
    if encoded.len() > limit {
        return Err(err("METHOD_LIMIT", message));
    }
    Ok(())
}

#[cfg(test)]
#[path = "methods_tests.rs"]
mod tests;
