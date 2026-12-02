use serde_json::Value;

use super::WidgetError;

pub(super) const MAX_DESCRIPTION_CHARS: usize = 160;

pub(super) fn check(body: &Value) -> Result<(), WidgetError> {
    let Some(given) = body.get("description").filter(|given| !given.is_null()) else {
        return Ok(());
    };
    let fits = given.as_str().map(str::trim).is_some_and(|text| {
        !text.is_empty()
            && text.chars().count() <= MAX_DESCRIPTION_CHARS
            && !text.chars().any(char::is_control)
    });

    if fits {
        Ok(())
    } else {
        Err(WidgetError::Description)
    }
}
