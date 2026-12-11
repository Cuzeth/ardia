use crate::ids::ProfileId;
use crate::profiles::Profile;
use crate::state::BrowserState;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagerPlugin {
    pub name: String,
    pub title: String,
    pub built_in: bool,
}

pub fn choice_plugin(choice: &str) -> Option<&str> {
    choice.strip_prefix("plugin:")
}

pub fn is_choice(value: &str) -> bool {
    value == "ardia"
        || value == "none"
        || choice_plugin(value).is_some_and(|name| {
            let mut chars = name.chars();
            chars
                .next()
                .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                && name.len() <= 40
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        })
}

pub fn sharing_data(state: &BrowserState, profile: &ProfileId) -> Vec<ProfileId> {
    let own = if profile.is_incognito() {
        profile.incognito_original()
    } else {
        profile.clone()
    };
    let Some(owner) = state.profiles.get(&own) else {
        return Vec::new();
    };
    let data_of = |p: &Profile| {
        p.data_id
            .clone()
            .unwrap_or_else(|| p.id.as_str().to_owned())
    };
    let data = data_of(owner);
    let mut order: Vec<ProfileId> = vec![ProfileId::new(&data)];
    let mut ids: Vec<&ProfileId> = state.profiles.keys().collect();
    ids.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    for id in ids {
        if !order.contains(id) {
            order.push(id.clone());
        }
    }
    order
        .into_iter()
        .filter(|id| state.profiles.get(id).is_some_and(|p| data_of(p) == data))
        .collect()
}

pub fn stored_choice(state: &BrowserState, profile: &ProfileId) -> Option<String> {
    sharing_data(state, profile)
        .into_iter()
        .filter_map(|id| {
            state
                .profiles
                .get(&id)
                .and_then(|p| p.password_manager.clone())
        })
        .find(|choice| is_choice(choice))
}

pub fn effective_choice(stored: Option<&str>, plugins: &[ManagerPlugin]) -> String {
    match stored {
        None => plugins
            .iter()
            .find(|p| p.built_in)
            .map_or_else(|| "ardia".to_owned(), |p| format!("plugin:{}", p.name)),
        Some(stored) => match choice_plugin(stored) {
            Some(name) if !plugins.iter().any(|p| p.name == name) => "ardia".to_owned(),
            _ => stored.to_owned(),
        },
    }
}

pub fn uses_ardia(state: &BrowserState, profile: &ProfileId, plugins: &[ManagerPlugin]) -> bool {
    let stored = stored_choice(state, profile);
    effective_choice(stored.as_deref(), plugins) == "ardia"
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::ids::{DEFAULT_PROFILE_ID, WindowId};
    use crate::persistence::session::{LoadOptions, SessionData};
    use ardia_theme::ProfileColor;

    fn fresh_state() -> BrowserState {
        BrowserState::from_session(SessionData::fresh(LoadOptions::default()), 1)
    }

    fn plugin(name: &str, built_in: bool) -> ManagerPlugin {
        ManagerPlugin {
            name: name.to_owned(),
            title: name.to_owned(),
            built_in,
        }
    }

    #[test]
    fn effective_choice_follows_ardia_none_and_plugin_fallback_rules() {
        let vault = vec![plugin("vault", false)];
        let built_in = vec![plugin("vault", true)];

        assert_eq!(effective_choice(None, &[]), "ardia");
        assert_eq!(effective_choice(None, &vault), "ardia");
        assert_eq!(effective_choice(None, &built_in), "plugin:vault");
        assert_eq!(effective_choice(Some("ardia"), &built_in), "ardia");
        assert_eq!(effective_choice(Some("none"), &vault), "none");
        assert_eq!(
            effective_choice(Some("plugin:vault"), &vault),
            "plugin:vault"
        );
        assert_eq!(effective_choice(Some("plugin:vault"), &[]), "ardia");
        assert_eq!(effective_choice(Some("plugin:gone"), &vault), "ardia");
        assert!(is_choice("ardia"));
        assert!(is_choice("none"));
        assert!(is_choice("plugin:vault-2"));
        assert!(!is_choice("plugin:Vault"));
        assert!(!is_choice("other"));
    }

    #[test]
    fn uses_ardia_respects_stored_choice_active_plugins_and_shared_browser_data() {
        let mut state = fresh_state();
        let default_id = ProfileId::new(DEFAULT_PROFILE_ID);
        let shared_id = ProfileId::new("work");
        let separate_id = ProfileId::new("personal-2");
        let mut shared = Profile::new(shared_id.clone(), "Work", ProfileColor::Blue, 2);
        shared.data_id = Some(DEFAULT_PROFILE_ID.to_owned());
        let separate = Profile::new(separate_id.clone(), "Other", ProfileColor::Plum, 3);
        let profiles = Arc::make_mut(&mut state.profiles);
        profiles.insert(shared_id.clone(), Arc::new(shared));
        profiles.insert(separate_id.clone(), Arc::new(separate));

        let active_vault = vec![plugin("vault", false)];
        let built_in_vault = vec![plugin("vault", true)];
        assert!(uses_ardia(&state, &default_id, &active_vault));
        assert!(uses_ardia(&state, &shared_id, &active_vault));
        assert!(uses_ardia(&state, &separate_id, &active_vault));
        assert!(!uses_ardia(&state, &default_id, &built_in_vault));
        assert!(!uses_ardia(&state, &shared_id, &built_in_vault));

        Arc::make_mut(
            Arc::make_mut(&mut state.profiles)
                .get_mut(&default_id)
                .unwrap(),
        )
        .password_manager = Some("none".to_owned());
        assert!(!uses_ardia(&state, &default_id, &[]));
        assert!(!uses_ardia(&state, &shared_id, &[]));
        assert!(!uses_ardia(
            &state,
            &ProfileId::incognito(&WindowId::new("w1"), &default_id),
            &[]
        ));
        assert!(uses_ardia(&state, &separate_id, &[]));

        Arc::make_mut(
            Arc::make_mut(&mut state.profiles)
                .get_mut(&default_id)
                .unwrap(),
        )
        .password_manager = Some("plugin:vault".to_owned());
        assert!(!uses_ardia(&state, &default_id, &active_vault));
        assert!(!uses_ardia(&state, &shared_id, &active_vault));
        assert!(uses_ardia(&state, &default_id, &[]));
        assert!(uses_ardia(&state, &shared_id, &[]));

        Arc::make_mut(
            Arc::make_mut(&mut state.profiles)
                .get_mut(&default_id)
                .unwrap(),
        )
        .password_manager = Some("ardia".to_owned());
        assert!(uses_ardia(&state, &default_id, &active_vault));
        assert!(uses_ardia(&state, &shared_id, &active_vault));
    }
}
