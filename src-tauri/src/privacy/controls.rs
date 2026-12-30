//! Windows privacy switches with one typed target list for detection, writes and undo.
//! Journal IDs keep the privacy: prefix used by releases before 1.9.1.
use crate::safety::{JournalEntry, RegVal};
use crate::tweaks::{self, Action, Tweak};
use serde_json::{json, Value};

const WIN11: u32 = 22000;
const SEARCH: &str = r"Software\Microsoft\Windows\CurrentVersion\SearchSettings";
const DELIVERY: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const PRIVACY: &str = r"Software\Microsoft\Windows\CurrentVersion\Privacy";
const AI: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\systemAIModels";
const INPUT: &str = r"Software\Microsoft\InputPersonalization";
const APP_POLICY: &str = r"SOFTWARE\Policies\Microsoft\Windows\AppPrivacy";
const SEARCH_POLICY: &str = r"SOFTWARE\Policies\Microsoft\Windows\Windows Search";

type Key = (&'static str, &'static str, &'static str);

fn user(path: &'static str, name: &'static str, value: u32) -> Action {
    Action::RegSet {
        root: "HKCU",
        path,
        name,
        value: RegVal::Dword(value),
    }
}

struct Control {
    tweak: Tweak,
    min_build: u32,
    policies: &'static [Key],
    confirm: bool,
}

impl Control {
    fn key(&self) -> &'static str {
        self.tweak.id.strip_prefix("privacy:").expect("privacy ID")
    }
    fn managed_by(mut self, policies: &'static [Key]) -> Self {
        self.policies = policies;
        self
    }
    fn since(mut self, build: u32) -> Self {
        self.min_build = build;
        self
    }
    fn individually(mut self) -> Self {
        self.confirm = true;
        self
    }
}

fn control(
    id: &'static str,
    name: &'static str,
    description: &'static str,
    risk: &'static str,
    actions: Vec<Action>,
) -> Control {
    Control {
        tweak: Tweak {
            id,
            name,
            category: "Windows AI & tracking",
            description,
            rationale: "Optional privacy setting",
            impact: description,
            risk,
            requires_admin: true,
            reversible: true,
            actions,
        },
        min_build: 10240,
        policies: &[],
        confirm: false,
    }
}

fn catalog(build: u32) -> Vec<Control> {
    let mut offers = vec![user(
        PRIVACY,
        "TailoredExperiencesWithDiagnosticDataEnabled",
        0,
    )];
    let mut ads = vec![user(
        r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo",
        "Enabled",
        0,
    )];
    let mut ink = vec![
        user(INPUT, "RestrictImplicitInkCollection", 1),
        user(INPUT, "RestrictImplicitTextCollection", 1),
        user(
            r"Software\Microsoft\InputPersonalization\TrainedDataStore",
            "HarvestContacts",
            0,
        ),
        user(
            r"Software\Microsoft\Personalization\Settings",
            "AcceptedPrivacyPolicy",
            0,
        ),
    ];
    if build >= WIN11 {
        offers.push(user(PRIVACY, "PersonalizedOffersEnabled", 0));
        ads.push(user(
            r"Software\Microsoft\Windows\CurrentVersion\CPSS\Store\AdvertisingInfo",
            "Value",
            0,
        ));
        ink.push(user(
            r"Software\Microsoft\Windows\CurrentVersion\CPSS\Store\InkingAndTypingPersonalization",
            "Value",
            0,
        ));
    }
    vec![
        control("privacy:prv_system_ai_off", "Disable local text and image generation",
            "Blocks access to Windows on-device AI models for all users on this PC. Apps that use these models may lose features. Cloud AI is unaffected.",
            "Medium", vec![Action::RegSet { root:"HKLM", path:AI, name:"Value", value:RegVal::Str("Deny".into()) }])
            .since(26100).managed_by(&[("HKLM", APP_POLICY,"LetAppsAccessSystemAIModels")]),
        control("privacy:prv_tailored_off", "Disable personalized offers",
            "Turn off personalized tips and offers based on Windows activity and diagnostic data for this account.", "Low", offers)
            .managed_by(&[("HKCU", r"Software\Policies\Microsoft\Windows\CloudContent","DisableTailoredExperiencesWithDiagnosticData")]),
        control("privacy:prv_language_list_off", "Limit website access to the language list",
            "Stops Windows from sharing your language list for local suggestions. Browsers can still have their own language preferences.",
            "Low", vec![user(r"Control Panel\International\User Profile","HttpAcceptLanguageOptOut",1)]),
        control("privacy:prv_settings_notifications_off", "Disable account notifications in Settings",
            "Hide optional account notifications in Windows Settings for the current user.", "Medium",
            vec![user(r"Software\Microsoft\Windows\CurrentVersion\SystemSettings\AccountNotifications","EnableAccountNotifications",0)]).since(WIN11),
        control("privacy:prv_silent_apps_off", "Block automatic installation of suggested apps",
            "Asks Windows to stop silently installing suggested apps. Microsoft does not document this setting. Its effect on current Windows 11 is unverified.", "Low",
            vec![user(DELIVERY,"SilentInstalledAppsEnabled",0)]).individually(),
        control("privacy:prv_sync_notices_off", "Hide sync provider notifications in Explorer",
            "Hides promotions from sync providers in File Explorer. Useful OneDrive notices may also disappear.", "Low",
            vec![user(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced","ShowSyncProviderNotifications",0)]).individually(),
        control("privacy:prv_settings_offers_off", "Disable recommendations and offers in Settings",
            "Hide suggested content and offers in Windows Settings. Start menu suggestions have their own switch.", "Low",
            vec![user(DELIVERY,"SubscribedContent-338393Enabled",0),user(DELIVERY,"SubscribedContent-353694Enabled",0),user(DELIVERY,"SubscribedContent-353696Enabled",0)]),
        control("privacy:prv_adid_off", "Disable advertising ID", "Prevent apps from using this Windows account’s advertising ID for personalized ads.", "Low", ads)
            .managed_by(&[("HKLM",r"Software\Policies\Microsoft\Windows\AdvertisingInfo","DisabledByGroupPolicy")]),
        control("privacy:prv_speech_off", "Disable online speech recognition",
            "Turns off Microsoft online speech recognition for this user. Voice typing may stop working. Offline speech recognition remains available.",
            "Medium",vec![user(r"Software\Microsoft\Speech_OneCore\Settings\OnlineSpeechPrivacy","HasAccepted",0)])
            .managed_by(&[("HKLM",r"Software\Policies\Microsoft\InputPersonalization","AllowInputPersonalization"),("HKCU",r"Software\Policies\Microsoft\InputPersonalization","AllowInputPersonalization")]),
        control("privacy:prv_ink_personalization_off", "Disable the custom inking and typing dictionary",
            "Stops Windows learning words from your typing and handwriting. Windows may clear learned words. Undo restores settings only, not lost words.", "High", ink).individually(),
        control("privacy:prv_inking_diagnostics_off", "Disable optional inking and typing diagnostics",
            "Disable optional typing and handwriting data contributions for this user. This does not change the personal dictionary.",
            "Low",vec![user(r"Software\Microsoft\Input\TIPC","Enabled",0)]),
        control("privacy:prv_diagnostic_viewer_off", "Turn off diagnostic data viewing",
            "Disable the local event transcript for Diagnostic Data Viewer on this PC. This does not delete data already sent to Microsoft.",
            "Medium",vec![Action::RegSet{root:"HKLM",path:r"SOFTWARE\Microsoft\Windows\CurrentVersion\Diagnostics\DiagTrack\EventTranscriptKey",name:"EnableEventTranscript",value:RegVal::Dword(0)}])
            .since(17134).managed_by(&[("HKLM",r"SOFTWARE\Policies\Microsoft\Windows\DataCollection","DisableDiagnosticDataViewer")]),
        control("privacy:prv_search_history_off","Disable device search history",
            "Stop Windows Search from saving new searches on this device for your account. Existing and online history are separate.", "Low",
            vec![user(SEARCH,"IsDeviceSearchHistoryEnabled",0)]).since(18362),
        control("privacy:prv_search_msa_off","Exclude Microsoft account content from Windows Search",
            "Turn off cloud content search for your personal Microsoft account. Local files remain searchable.", "Low",
            vec![user(SEARCH,"IsMSACloudSearchEnabled",0)]).since(18362).managed_by(&[("HKLM",SEARCH_POLICY,"AllowCloudSearch")]),
        control("privacy:prv_search_work_off","Exclude work or school content from Windows Search",
            "Turn off cloud content search for your work or school account. This leaves your personal account setting unchanged.", "Low",
            vec![user(SEARCH,"IsAADCloudSearchEnabled",0)]).since(18362).managed_by(&[("HKLM",SEARCH_POLICY,"AllowCloudSearch")]),
    ]
}

fn windows_build() -> Result<u32, String> {
    match tweaks::reg_read(
        "HKLM",
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "CurrentBuild",
    )? {
        Some(RegVal::Str(build)) => build.parse().map_err(|_| "Invalid Windows build".into()),
        _ => Err("Windows build unavailable".into()),
    }
}

fn declares(control: &Control, root: &str, path: &str, name: &str) -> bool {
    control.tweak.actions.iter().any(|a| matches!(a, Action::RegSet { root:r, path:p, name:n, .. }
        if r.eq_ignore_ascii_case(root) && p.eq_ignore_ascii_case(path) && n.eq_ignore_ascii_case(name)))
}

fn definitions() -> &'static [Control] {
    static ALL: std::sync::OnceLock<Vec<Control>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| catalog(u32::MAX))
}

pub(crate) fn declared(id: Option<&str>, root: &str, path: &str, name: &str) -> bool {
    definitions()
        .iter()
        .any(|c| id.is_none_or(|key| c.key() == key) && declares(c, root, path, name))
}

pub(super) fn contains(id: &str) -> bool {
    definitions().iter().any(|c| c.key() == id)
}

#[derive(Debug, PartialEq)]
pub(super) enum State {
    Applied,
    Partial,
    Pending,
    Unsupported,
    Managed,
}

fn inspect(
    c: &Control,
    build: u32,
    mut read: impl FnMut(&str, &str, &str) -> Result<Option<RegVal>, String>,
) -> Result<State, String> {
    if build < c.min_build {
        return Ok(State::Unsupported);
    }
    for &(root, path, name) in c.policies {
        if read(root, path, name)?.is_some() {
            return Ok(State::Managed);
        }
    }
    let mut matched = 0;
    for action in &c.tweak.actions {
        let Action::RegSet {
            root,
            path,
            name,
            value,
        } = action
        else {
            return Err("Expected registry action".into());
        };
        let current = read(root, path, name)?;
        // Do not create a consent store for an absent Windows capability.
        if *path == AI && current.is_none() {
            return Ok(State::Unsupported);
        }
        match (&current, value) {
            (Some(RegVal::Dword(_)), RegVal::Dword(_)) | (None, RegVal::Dword(_)) => {}
            (Some(RegVal::Str(s)), RegVal::Str(_))
                if matches!(s.as_str(), "Allow" | "Deny" | "Prompt") => {}
            _ => return Err(format!("Unexpected value at {root}\\{path}\\{name}")),
        }
        if current.as_ref() == Some(value) {
            matched += 1;
        }
    }
    Ok(if matched == 0 {
        State::Pending
    } else if matched == c.tweak.actions.len() {
        State::Applied
    } else {
        State::Partial
    })
}

pub(super) fn rows(journal: &[JournalEntry]) -> Result<Vec<Value>, String> {
    let build = windows_build()?;
    Ok(catalog(build).iter().map(|c| {
        let t=&c.tweak;
        let state=inspect(c,build,tweaks::reg_read);
        let saved=tweaks::open_entry_id(journal,t.id).is_some();
        let blocked=match &state {
            Ok(State::Unsupported)=>Some("unsupported"),
            Ok(State::Managed)=>Some("managed"),
            Err(_)=>Some("unreadable"),
            _=>None,
        };
        json!({"id":c.key(),"category":t.category,"name":t.name,"description":t.description,"risk":t.risk,
            "applied":matches!(state,Ok(State::Applied)), "partial":matches!(state,Ok(State::Partial)),
            "canRevert":saved,"blocked":blocked,"individual":c.confirm,"captured":saved,
            "native":true,"machine":t.actions.iter().any(|a|matches!(a,Action::RegSet{root:"HKLM",..}))})
    }).collect())
}

pub(super) fn apply(id: &str) -> Result<Value, String> {
    let guard = tweaks::engine_guard()?;
    let build = windows_build()?;
    let c = catalog(build)
        .into_iter()
        .find(|c| c.key() == id)
        .ok_or("Unknown privacy switch")?;
    match inspect(&c, build, tweaks::reg_read)? {
        State::Managed => return Err("This setting is managed by policy.".into()),
        State::Unsupported => return Err("This setting is not available on this PC.".into()),
        State::Applied => return Ok(json!({"ok":true,"status":"already_applied"})),
        State::Pending | State::Partial => {}
    }
    let result = tweaks::apply_definition(c.tweak.clone(), &guard)?;
    let token = result["entryId"].as_str().ok_or("Missing restore token")?;
    if !matches!(inspect(&c, build, tweaks::reg_read), Ok(State::Applied)) {
        return match tweaks::revert_entry_locked(token, &guard) {
            Ok(_) => Err("Windows did not keep this setting. Changes rolled back.".into()),
            Err(e) => Err(format!(
                "Verification failed. Restore {token} in Reports: {e}"
            )),
        };
    }
    Ok(json!({"ok":true,"entryId":token}))
}

pub(super) fn revert(id: &str) -> Result<Value, String> {
    let guard = tweaks::engine_guard()?;
    let build = windows_build()?;
    let c = catalog(build)
        .into_iter()
        .find(|c| c.key() == id)
        .ok_or("Unknown privacy switch")?;
    if matches!(
        inspect(&c, build, tweaks::reg_read)?,
        State::Managed | State::Unsupported
    ) {
        return Err("This setting is unavailable or managed by policy.".into());
    }
    let token = tweaks::open_entry_id(&crate::safety::load_current_journal()?, c.tweak.id)
        .ok_or("No captured original. Change this setting in Windows.")?;
    tweaks::revert_entry_locked(&token, &guard)?;
    Ok(json!({"ok":true,"entryId":token}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn item(id: &str) -> &'static Control {
        definitions().iter().find(|c| c.key() == id).unwrap()
    }

    fn desired(c: &Control, r: &str, p: &str, n: &str) -> Option<RegVal> {
        c.tweak.actions.iter().find_map(|action| match action {
            Action::RegSet {
                root,
                path,
                name,
                value,
            } if (*root, *path, *name) == (r, p, n) => Some(value.clone()),
            _ => None,
        })
    }

    #[test]
    fn optional_clutter_controls_require_explicit_zero() {
        for (id, name) in [
            ("prv_silent_apps_off", "SilentInstalledAppsEnabled"),
            ("prv_sync_notices_off", "ShowSyncProviderNotifications"),
        ] {
            let c = item(id);
            assert!(c.confirm);
            for initial in [None, Some(RegVal::Dword(1))] {
                assert_eq!(
                    inspect(c, 26100, |root, _, key| {
                        assert_eq!((root, key), ("HKCU", name));
                        Ok(initial.clone())
                    })
                    .unwrap(),
                    State::Pending
                );
            }
            assert_eq!(
                inspect(c, 26100, |_, _, _| Ok(Some(RegVal::Dword(0)))).unwrap(),
                State::Applied
            );
        }
    }

    #[test]
    fn exact_status_checks_every_target_and_isolates_account_types() {
        let mut keys = HashSet::new();
        let mut ids = HashSet::new();
        for c in definitions() {
            assert!(ids.insert(c.key()));
            assert!(!c.tweak.actions.is_empty());
            assert!(c.tweak.requires_admin && c.tweak.reversible);
            assert_eq!(
                inspect(c, 26300, |r, p, n| Ok(desired(c, r, p, n))).unwrap(),
                State::Applied
            );
            for a in &c.tweak.actions {
                let Action::RegSet {
                    root, path, name, ..
                } = a
                else {
                    panic!()
                };
                assert!(keys.insert((root, path, name)), "{name} overlaps");
                assert!(declared(Some(c.key()), root, path, name));
                assert!(!declared(Some("other"), root, path, name));
                assert!(!declared(Some(c.key()), root, path, "unknown"));
                let state = inspect(c, 26300, |r, p, n| {
                    Ok(if (*root, *path, *name) == (r, p, n) {
                        None
                    } else {
                        desired(c, r, p, n)
                    })
                })
                .unwrap();
                assert_ne!(state, State::Applied);
                if c.tweak.actions.len() > 1 {
                    assert_eq!(state, State::Partial);
                }
            }
        }
        assert_eq!(ids.len(), 15);
        assert!(declared(
            Some("prv_search_msa_off"),
            "HKCU",
            SEARCH,
            "IsMSACloudSearchEnabled"
        ));
        assert!(!declared(
            Some("prv_search_work_off"),
            "HKCU",
            SEARCH,
            "IsMSACloudSearchEnabled"
        ));
        assert!(!contains("prv_delete_diagnostics"));
        assert!(item("prv_ink_personalization_off").confirm);
    }

    #[test]
    fn system_ai_uses_device_consent_and_respects_unavailable_or_managed_states() {
        let c = item("prv_system_ai_off");
        assert_eq!(
            inspect(c, 26300, |_, _, _| Ok(None)).unwrap(),
            State::Unsupported
        );
        assert_eq!(
            inspect(c, 22000, |_, _, _| panic!()).unwrap(),
            State::Unsupported
        );
        assert_eq!(
            inspect(c, 26300, |_, _, _| Ok(Some(RegVal::Dword(1)))).unwrap(),
            State::Managed
        );
        assert_eq!(
            inspect(c, 26300, |r, p, n| Ok(if p == AI {
                assert_eq!((r, n), ("HKLM", "Value"));
                Some(RegVal::Str("Allow".into()))
            } else {
                None
            }))
            .unwrap(),
            State::Pending
        );
        assert!(inspect(c, 26300, |_, _, _| Err("access denied".into())).is_err());
        assert!(inspect(
            c,
            26300,
            |_, p, _| Ok((p == AI).then_some(RegVal::Dword(0)))
        )
        .is_err());
    }

    #[test]
    fn windows_11_cannot_report_legacy_only_values_as_complete() {
        let legacy = catalog(19045);
        for id in [
            "prv_adid_off",
            "prv_tailored_off",
            "prv_ink_personalization_off",
        ] {
            let old = legacy.iter().find(|c| c.key() == id).unwrap();
            assert_eq!(
                inspect(old, 19045, |r, p, n| Ok(desired(old, r, p, n))).unwrap(),
                State::Applied
            );
            for build in [26200, 26300] {
                assert_eq!(
                    inspect(item(id), build, |r, p, n| Ok(desired(old, r, p, n))).unwrap(),
                    State::Partial
                );
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn installed_windows_privacy_scan_is_read_only() {
        let rows = rows(&[]).unwrap();
        assert_eq!(rows.len(), definitions().len());
        assert!(rows
            .iter()
            .all(|r| r["canRevert"] == false && (r["blocked"].is_null() || r["applied"] == false)));
    }

    #[cfg(windows)]
    #[test]
    fn isolated_registry_roundtrip_restores_absence_and_original_value() {
        use crate::safety::ChangeItem;
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let path = format!(r"Software\ADHyperOptimize-test-{}", rand::random::<u64>());
        let (key, _) = hkcu.create_subkey(&path).unwrap();
        key.set_value("original", &1u32).unwrap();
        let result = std::panic::catch_unwind(|| {
            for (name, new, prev) in [
                ("original", RegVal::Dword(0), Some(RegVal::Dword(1))),
                ("missing", RegVal::Str("Deny".into()), None),
            ] {
                let step = ChangeItem::Registry {
                    root: "HKCU".into(),
                    path: path.clone(),
                    name: name.into(),
                    new: new.clone(),
                    prev: prev.clone(),
                };
                tweaks::apply_item(&step).unwrap();
                assert_eq!(tweaks::reg_read("HKCU", &path, name).unwrap(), Some(new));
                tweaks::revert_item(&step).unwrap();
                assert_eq!(tweaks::reg_read("HKCU", &path, name).unwrap(), prev);
            }
        });
        drop(key);
        hkcu.delete_subkey(&path).unwrap();
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }
}
