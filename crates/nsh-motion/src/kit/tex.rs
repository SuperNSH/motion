use serde_json::Value;

use super::Kit;

pub(super) fn run(_name: &str, _args: &Value, _kit: &Kit) -> Option<Result<Value, String>> {
    None
}
