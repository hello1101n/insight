use serde::{Deserialize, Serialize};
use thiserror::Error;

pub(crate) const MAX_LABEL_CHARS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(crate) struct FieldLabel(String);

#[derive(Debug, Error)]
#[error("a field `label` is 1 to {MAX_LABEL_CHARS} characters of text on one line")]
pub(crate) struct LabelError;

impl TryFrom<String> for FieldLabel {
    type Error = LabelError;

    fn try_from(given: String) -> Result<Self, Self::Error> {
        let text = given.trim();
        let fits = !text.is_empty()
            && text.chars().count() <= MAX_LABEL_CHARS
            && !text.chars().any(char::is_control);

        if fits {
            Ok(Self(text.to_owned()))
        } else {
            Err(LabelError)
        }
    }
}

impl From<FieldLabel> for String {
    fn from(label: FieldLabel) -> Self {
        label.0
    }
}
