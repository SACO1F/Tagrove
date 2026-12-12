//! User-authored reasons and their links within a branch snapshot.
use crate::{boards, model::Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub(crate) const MAX_DECISIONS: usize = 256;
pub(crate) const MAX_DECISION_BYTES: usize = 256 * 1024;
pub(crate) const MAX_LINKS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "camelCase")]
pub(crate) enum Link {
    Material(String),
    Reference(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Decision {
    pub version: u64,
    pub explanation: String,
    pub reason: String,
    pub links: BTreeSet<Link>,
}

impl Decision {
    pub(crate) fn validate(&self) -> Result<()> {
        boards::version(self.version)?;
        boards::text(&self.explanation, 4096)?;
        boards::text(&self.reason, 4096)?;
        if self.explanation.trim().is_empty() || self.reason.trim().is_empty() {
            return Err(crate::model::err("BRANCH_INVALID", "取舍需填写说明和理由"));
        }
        if !(1..=MAX_LINKS).contains(&self.links.len()) {
            return Err(crate::model::err(
                "BRANCH_INVALID",
                "取舍需关联 1 至 32 条资料或引用",
            ));
        }
        Ok(())
    }

    pub(crate) fn same_content(&self, other: &Self) -> bool {
        self.explanation == other.explanation
            && self.reason == other.reason
            && self.links == other.links
    }
}
