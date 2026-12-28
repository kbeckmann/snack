//! Sends a long list as changes to the one sent before.
//!
//! The new list is described as segments: `[start, count]` copies rows of the
//! old list, `{"rows": […]}` holds new ones. That covers what a transcript
//! does (rows added at either end, changed in place, or all replaced) without
//! the app comparing anything.
use std::collections::HashMap;

/// The segments that make `new` from `old`, as JSON.
pub fn segments(old: &[String], new: &[String]) -> String {
    let places: HashMap<&str, usize> = old.iter().enumerate().map(|(index, row)| (row.as_str(), index)).collect();
    enum Segment { Copy(usize, usize), Rows(usize, usize) }
    let mut segments: Vec<Segment> = Vec::new();
    for (index, row) in new.iter().enumerate() {
        match segments.last_mut() {
            // Prefer the row that follows: equal rows may be in many places.
            Some(Segment::Copy(start, count)) if old.get(*start + *count) == Some(row) => { *count += 1; continue; }
            Some(Segment::Rows(_, count)) if !places.contains_key(row.as_str()) => { *count += 1; continue; }
            _ => {}
        }
        segments.push(match places.get(row.as_str()) { Some(&start) => Segment::Copy(start, 1), None => Segment::Rows(index, 1) });
    }
    let mut out = String::from("[");
    for (index, segment) in segments.iter().enumerate() {
        if index > 0 { out.push(','); }
        match *segment {
            Segment::Copy(start, count) => out.push_str(&format!("[{start},{count}]")),
            Segment::Rows(start, count) => {
                out.push_str("{\"rows\":[");
                out.push_str(&new[start..start + count].join(","));
                out.push_str("]}");
            }
        }
    }
    out.push(']');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mobile::json::Value;

    // What the app does with the segments.
    fn apply(old: &[String], segments: &str) -> Vec<String> {
        let Some(Value::List(segments)) = Value::parse(segments) else { panic!("{segments}") };
        segments.iter().flat_map(|segment| match segment {
            Value::List(range) => {
                let [Value::Int(start), Value::Int(count)] = range[..] else { panic!() };
                old[start as usize..(start + count) as usize].to_vec()
            }
            segment => {
                let Some(Value::List(rows)) = segment.get("rows") else { panic!() };
                rows.iter().map(Value::encode).collect()
            }
        }).collect()
    }

    fn rows(numbers: &[i64]) -> Vec<String> { numbers.iter().map(i64::to_string).collect() }

    #[test]
    fn typical_changes_are_small() {
        let old = rows(&[1, 2, 3, 4]);
        assert_eq!(segments(&old, &old), "[[0,4]]");
        assert_eq!(segments(&old, &rows(&[1, 2, 3, 4, 5])), r#"[[0,4],{"rows":[5]}]"#);
        assert_eq!(segments(&old, &rows(&[8, 9, 1, 2, 3, 4])), r#"[{"rows":[8,9]},[0,4]]"#);
        assert_eq!(segments(&old, &rows(&[1, 7, 3, 4])), r#"[[0,1],{"rows":[7]},[2,2]]"#);
        assert_eq!(segments(&old, &rows(&[3, 4])), "[[2,2]]");
        assert_eq!(segments(&old, &[]), "[]");
    }

    #[test]
    fn any_change_can_be_applied() {
        // A small deterministic generator, with many repeated rows.
        let mut state = 7u64;
        let mut next = |limit: u64| { state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (state >> 33) % limit };
        for _ in 0..2_000 {
            let mut list = |_| { let length = next(12); (0..length).map(|_| next(9).to_string()).collect::<Vec<_>>() };
            let (old, new) = (list(0), list(1));
            assert_eq!(apply(&old, &segments(&old, &new)), new, "{old:?}");
        }
    }
}
