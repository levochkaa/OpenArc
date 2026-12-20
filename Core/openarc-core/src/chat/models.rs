//! The models the chat answers with and which of them its menu lists (`BrowserChatModelChoice`,
//! `BrowserChatModelList`).

use std::cmp::Ordering;

use serde_json::Value;

use super::files::{DEFAULT_MODEL_ID, OPENAI_PROVIDER};

/// A model the chat can answer with, as the agent lists it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ModelChoice {
    pub provider: String,
    pub id: String,
    pub name: String,
}

impl ModelChoice {
    /// A model of the agent's `get_available_models` or `get_state`; none for its "unknown".
    pub fn from_json(value: &Value) -> Option<Self> {
        let provider = value.get("provider")?.as_str()?;
        let id = value.get("id")?.as_str()?;
        if id == "unknown" {
            return None;
        }
        let name = value.get("name").and_then(Value::as_str).unwrap_or(id);
        Some(Self { provider: provider.to_owned(), id: id.to_owned(), name: name.to_owned() })
    }

    /// The model's key in the list of shown models.
    pub fn key(&self) -> String {
        format!("{}/{}", self.provider, self.id)
    }
}

/// Pi includes this alias in its catalog, but a ChatGPT account cannot use it.
pub fn supported(provider: &str, id: &str) -> bool {
    provider != OPENAI_PROVIDER || !id.eq_ignore_ascii_case("chat-latest")
}

/// Apply the same filter on startup and when Pi refreshes its catalog.
pub fn listed(catalog: &[Value]) -> Vec<ModelChoice> {
    catalog.iter().filter_map(ModelChoice::from_json).filter(|m| supported(&m.provider, &m.id)).collect()
}

/// The few current models the menu lists until the person changes it.
pub fn default_shown() -> Vec<String> {
    let mut shown: Vec<String> = [DEFAULT_MODEL_ID, "gpt-6.3-astra", "gpt-6.1-terra"]
        .iter()
        .map(|id| format!("{OPENAI_PROVIDER}/{id}"))
        .collect();
    shown.sort();
    shown
}

/// The models the menu lists, newest first. The model in use stays listed, and a plan that offers none of the
/// shown ones lists all of its own.
pub fn menu(models: &[ModelChoice], shown: &[String], current: Option<&ModelChoice>) -> Vec<ModelChoice> {
    let listed: Vec<ModelChoice> =
        models.iter().filter(|model| shown.contains(&model.key()) || Some(*model) == current).cloned().collect();
    if listed.iter().any(|model| Some(model) != current) { sorted(&listed) } else { sorted(models) }
}

/// Newest first: by the version in the model's ID (GPT-6.2 before GPT-6.1 before GPT-5), the
/// o-series between GPT-4.1 and GPT-5, and models without a version last. One version's models go by name.
pub fn sorted(models: &[ModelChoice]) -> Vec<ModelChoice> {
    let mut indexed: Vec<(usize, &ModelChoice)> = models.iter().enumerate().collect();
    indexed.sort_by(|(first_index, first), (second_index, second)| {
        rank(second)
            .total_cmp(&rank(first))
            .then_with(|| natural(&first.name, &second.name))
            .then(first_index.cmp(second_index))
    });
    indexed.into_iter().map(|(_, model)| model.clone()).collect()
}

/// How new a model is, from its ID: higher is newer, and an ID without a version ranks below every version.
fn rank(model: &ModelChoice) -> f64 {
    let id = model.id.to_lowercase();
    if let Some(rest) = id.strip_prefix("gpt-") {
        let (major, rest) = leading_number(rest);
        if let Some(major) = major {
            let minor = rest.strip_prefix('.').and_then(|rest| leading_number(rest).0).unwrap_or(0.);
            return major + minor / 100.;
        }
    }
    // o1, o3, o4-mini came after GPT-4.1 and before GPT-5.
    if let Some(rest) = id.strip_prefix('o')
        && let (Some(number), _) = leading_number(rest)
    {
        return 4.5 + number / 100.;
    }
    -1.
}

fn leading_number(text: &str) -> (Option<f64>, &str) {
    let end = text.find(|char: char| !char.is_ascii_digit()).unwrap_or(text.len());
    if end == 0 { (None, text) } else { (text[..end].parse().ok(), &text[end..]) }
}

/// `localizedStandardCompare`, as far as model names need it: case apart, numbers by value.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |chars: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut digits = String::new();
                    while let Some(char) = chars.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(char);
                        chars.next();
                    }
                    digits.trim_start_matches('0').to_owned()
                };
                let (x, y) = (take(&mut a), take(&mut b));
                let order = x.len().cmp(&y.len()).then_with(|| x.cmp(&y));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = x.to_lowercase().cmp(y.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                a.next();
                b.next();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, name: &str) -> ModelChoice {
        ModelChoice { provider: "openai".into(), id: id.into(), name: name.into() }
    }

    #[test]
    fn models_sort_newest_first() {
        let models = [
            model("gpt-4.1", "GPT-4.1"),
            model("o3", "o3"),
            model("gpt-5", "GPT-5"),
            model("codex-mini", "Codex Mini"),
            model("gpt-6.2-sol", "GPT-6.2 Sol"),
            model("gpt-6.2-astra", "GPT-6.2 Astra"),
            model("gpt-6.1-terra", "GPT-6.1 Terra"),
        ];
        let names: Vec<String> = sorted(&models).into_iter().map(|model| model.name).collect();
        assert_eq!(names, ["GPT-6.2 Astra", "GPT-6.2 Sol", "GPT-6.1 Terra", "GPT-5", "o3", "GPT-4.1", "Codex Mini"]);
    }

    #[test]
    fn the_menu_keeps_the_current_model_and_falls_back_to_all() {
        let models = [model("gpt-6.2-sol", "Sol"), model("gpt-5", "Five"), model("o3", "o3")];
        let shown = default_shown();
        let versions = [model("gpt-6.2-astra", "Previous"), model("gpt-6.3-astra", "Latest")];
        assert_eq!(menu(&versions, &shown, None), [versions[1].clone()]);
        assert_eq!(menu(&versions, &shown, Some(&versions[0])).len(), 2);
        let listed: Vec<String> = menu(&models, &shown, Some(&models[1])).into_iter().map(|m| m.id).collect();
        assert_eq!(listed, ["gpt-6.2-sol", "gpt-5"]);
        let other = [model("x-1", "X"), model("y-2", "Y")];
        assert_eq!(menu(&other, &shown, Some(&other[0])).len(), 2);
        assert_eq!(ModelChoice::from_json(&serde_json::json!({"provider": "openai", "id": "unknown"})), None);
    }

    #[test]
    fn a_model_a_chatgpt_sign_in_cannot_use_is_not_listed() {
        let catalog = serde_json::json!([
            {"provider": "openai", "id": "chat-latest"},
            {"provider": "openai", "id": "gpt-6.2-sol"},
            {"provider": "other", "id": "chat-latest"},
            {"provider": "openai", "id": "unknown"}
        ]);
        let models = listed(catalog.as_array().unwrap());
        assert_eq!(
            models.iter().map(ModelChoice::key).collect::<Vec<_>>(),
            ["openai/gpt-6.2-sol", "other/chat-latest"]
        );
        assert!(!default_shown().iter().any(|key| key.ends_with("/chat-latest")));
        let stale = model("chat-latest", "Chat Latest");
        assert_eq!(menu(&models, &[stale.key()], Some(&stale)).len(), 2);
    }
}
