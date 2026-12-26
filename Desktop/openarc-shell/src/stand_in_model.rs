//! Max's model in a windowless check ([`crate::ui_check`]): it answers each task at once and the same every time, in
//! the shape `openarc_core::max_chatgpt::tasks` gives an answer. Tidy Tabs groups tabs by what their titles end with,
//! after a dash; Instant Links searches for the words as they came, and "top 3" wants three results.

use serde_json::{Value, json};

pub(crate) fn answer(task: &str, request: &Value) -> Result<Value, Option<String>> {
    let words = |key: &str| request[key].as_str().unwrap_or_default();
    Ok(match task {
        "tidyTabs" => {
            let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
            for (place, tab) in request["tabs"].as_array().into_iter().flatten().enumerate() {
                let Some((_, topic)) = tab["title"].as_str().and_then(|title| title.rsplit_once(" – ")) else {
                    continue;
                };
                match groups.iter_mut().find(|(name, _)| name == topic) {
                    Some((_, tabs)) => tabs.push(place),
                    None => groups.push((topic.to_owned(), vec![place])),
                }
            }
            json!({"groups": groups.iter().map(|(name, tabs)| json!({"name": name, "tabs": tabs})).collect::<Vec<_>>()})
        }
        "tidyTitle" => json!({"title": words("title").split(" – ").next()}),
        "tidyDownloadName" => json!({"name": words("fileName")}),
        "linkSummary" => json!({"title": "", "headline": "One main point", "points": ["One fact", "Another fact"]}),
        "instantLinks" => {
            let query = words("query");
            let results = query.split_once("top ").and_then(|(_, rest)| rest.split(' ').next()?.parse().ok());
            json!({"searches": [query], "resultsPerSearch": results.unwrap_or(1), "layout": "tabs", "folderName": ""})
        }
        "pageWatchVerdict" => json!({"message": "It happened."}),
        "boost" => json!({"name": "Gray", "css": "html { filter: grayscale(1); }", "javaScript": ""}),
        _ => return Err(None),
    })
}

/// What a task whose text streams writes.
pub(crate) fn text(task: &str, request: &Value) -> String {
    let title = request["title"].as_str().unwrap_or("the page");
    if task == "summary" { format!("A summary of {title}.") } else { format!("An answer about {title}.") }
}
