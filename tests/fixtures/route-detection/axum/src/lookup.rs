use std::collections::HashMap;

pub fn lookup(m: &HashMap<String, i32>) -> Option<&i32> {
    m.get("k")
}
