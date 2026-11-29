//! The Swift Today group rules' answers for made-up groups and reorderings
//! (`tests/fixtures/today-group-cases.json.gz`). `OPENARC_TODAY_GROUP_FIXTURE` names a larger fixture.

use std::io::Read;

use serde_json::{Value, json};

use super::*;

fn sorted(groups: &[CoreTodayGroup]) -> String {
    String::from_utf8(Json::Array(groups.iter().map(group_json).collect()).write(json::Format::SORTED).unwrap())
        .unwrap()
}

fn tabs(value: &Value) -> Vec<CoreTodayTab> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|tab| CoreTodayTab {
            id: tab[0].as_str().unwrap().to_owned(),
            sync_id: tab[1].as_str().unwrap().to_owned(),
            space_id: tab[2].as_str().unwrap().to_owned(),
        })
        .collect()
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_owned()).collect()
}

fn edit(edit: Option<CoreTodayGroupEdit>) -> Value {
    edit.map_or(Value::Null, |edit| json!({"groups": sorted(&edit.groups), "order": edit.order}))
}

#[test]
fn groups_match_the_swift_ones() {
    let path = std::env::var("OPENARC_TODAY_GROUP_FIXTURE")
        .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/today-group-cases.json.gz"), Into::into);
    let mut raw = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut failures = Vec::new();
    let mut check = |name: String, got: Value, want: &Value| {
        if got != *want {
            failures.push(format!("{name}: {got}\n  != {want}"));
        }
    };
    for (index, (case, want)) in
        fixture["input"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap()).enumerate()
    {
        let groups = json::array(&case["groups"], group).unwrap();
        let (today, previous) = (tabs(&case["today"]), tabs(&case["previous"]));
        let spaces = |tabs: &[CoreTodayTab]| {
            let mut spaces: Vec<CoreTodaySpace> = Vec::new();
            for tab in tabs {
                match spaces.iter_mut().find(|space| space.space_id == tab.space_id) {
                    Some(space) => space.sync_ids.push(tab.sync_id.clone()),
                    None => spaces
                        .push(CoreTodaySpace { space_id: tab.space_id.clone(), sync_ids: vec![tab.sync_id.clone()] }),
                }
            }
            spaces
        };
        let previous_spaces = (previous != today).then(|| spaces(&previous));
        let pruned = groups_pruned(groups.clone(), spaces(&today), previous_spaces);
        check(format!("case {index} prune"), json!(pruned.map(|groups| sorted(&groups))), &want["prune"]);
        let space = case["space"].as_str().unwrap();
        let in_space: Vec<CoreTodayTab> = today.iter().filter(|tab| tab.space_id == space).cloned().collect();
        let created = folder_created(groups.clone(), in_space, strings(&case["chosen"])).map_or(Value::Null, |plan| {
            json!({"groups": sorted(&plan.edit.groups), "order": plan.edit.order, "members": plan.member_sync_ids})
        });
        check(format!("case {index} create"), created, &want["create"]);
        let tab = case["tab"].as_str().unwrap().to_owned();
        let moved = tab_moved_to_folder(
            groups.clone(),
            today.clone(),
            tab.clone(),
            case["folder"].as_str().unwrap().to_owned(),
        );
        check(format!("case {index} move"), edit(moved), &want["move"]);
        check(format!("case {index} remove"), edit(tab_removed_from_group(groups, today, tab)), &want["remove"]);
        let in_space: Vec<CoreTodayTab> =
            tabs(&case["today"]).into_iter().filter(|tab| tab.space_id == space).collect();
        let proposals: Vec<CoreTidyGroup> = case["tidy"]
            .as_array()
            .unwrap()
            .iter()
            .map(|proposal| CoreTidyGroup {
                title: proposal[0].as_str().unwrap().to_owned(),
                tab_ids: strings(&proposal[1]),
            })
            .collect();
        let ids: Vec<String> = (0..proposals.len()).map(|index| format!("n{index}")).collect();
        check(
            format!("case {index} tidy"),
            edit(groups_tidied(in_space, space.to_owned(), proposals, ids)),
            &want["tidy"],
        );
        let new_groups = json::array(&case["newGroups"], group).unwrap();
        let regrouped = groups_regrouped(json::array(&case["groups"], group).unwrap(), space.to_owned(), new_groups);
        check(format!("case {index} regroup"), json!(sorted(&regrouped)), &want["regroup"]);
        check(
            format!("case {index} moved"),
            json!(moved_sync_ids(strings(&case["old"]), strings(&case["new"]))),
            &want["moved"],
        );
    }
    for (text, want) in fixture["input"]["stored"].as_array().unwrap().iter().zip(fixture["stored"].as_array().unwrap())
    {
        let got = groups_read(Bytes(text.as_str().unwrap().as_bytes().to_vec())).map(|groups| sorted(&groups));
        check(format!("stored {text}"), json!(got), want);
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(8)].join("\n"));
}
