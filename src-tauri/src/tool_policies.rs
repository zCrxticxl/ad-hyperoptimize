use crate::{
    safety::RegVal,
    tweaks::{Action, Tweak},
};

const SYSTEM: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\System";
pub const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";

fn policy(
    id: &'static str,
    name: &'static str,
    impact: &'static str,
    root: &'static str,
    path: &'static str,
    key: &'static str,
    value: u32,
) -> Tweak {
    Tweak {
        id,
        name,
        category: "Windows tools",
        description: impact,
        rationale: "Optional Windows configuration; no gaming performance claim.",
        impact,
        requires_admin: root == "HKLM",
        reversible: true,
        risk: "Medium",
        actions: vec![Action::RegSet {
            root,
            path,
            name: key,
            value: RegVal::Dword(value),
        }],
    }
}
pub fn catalog() -> Vec<Tweak> {
    let office_telemetry = r"Software\Policies\Microsoft\Office\16.0\OSM";
    let mut legacy_office = policy(
        "office_dashboard_off",
        "Disable Office 2016 Telemetry Dashboard logging",
        "Stop local logging and uploads by the legacy Office Telemetry Agent. Restart Office.",
        "HKCU",
        office_telemetry,
        "EnableLogging",
        0,
    );
    legacy_office.actions.push(Action::RegSet {
        root: "HKCU",
        path: office_telemetry,
        name: "EnableUpload",
        value: RegVal::Dword(0),
    });
    let paint = r"Software\Microsoft\Windows\CurrentVersion\Policies\Paint";
    let mut paint_ai = policy(
        "paint_ai_off",
        "Disable AI features in Paint",
        "Turn off Cocreator, Image Creator and generative fill in Paint for all users. Restart Paint.",
        "HKLM",
        paint,
        "DisableCocreator",
        1,
    );
    for name in ["DisableImageCreator", "DisableGenerativeFill"] {
        paint_ai.actions.push(Action::RegSet {
            root: "HKLM",
            path: paint,
            name,
            value: RegVal::Dword(1),
        });
    }
    vec![
        legacy_office,
        paint_ai,
        policy("click_to_do_off","Disable Click to Do","Turn off Click to Do, which takes a screenshot and analyzes it on this PC when you open it. Only for Windows versions that support this policy.", "HKLM",r"Software\Policies\Microsoft\Windows\WindowsAI","DisableClickToDo",1),
        policy("office_diagnostics", "Limit Office diagnostic data", "Set Microsoft 365 Apps diagnostic data to Neither on editions that support this policy. Restart Office.", "HKCU",r"Software\Policies\Microsoft\Office\16.0\Common\ClientTelemetry","SendTelemetry",3),
        policy("copilot_legacy_off","Disable legacy Windows Copilot","Set the Windows Copilot policy for this account. This does not uninstall the standalone Copilot app or change Edge.", "HKCU",r"Software\Policies\Microsoft\Windows\WindowsCopilot","TurnOffWindowsCopilot",1),
        policy("edge_copilot_sidebar_off","Disable the Edge sidebar","Disable the sidebar that hosts Copilot on supported Edge versions. Other sidebar apps are also hidden.", "HKLM",r"Software\Policies\Microsoft\Edge","HubsSidebarEnabled",0),
        policy("recall_snapshots_off","Prevent Recall snapshots","Prevent Windows AI from saving Recall snapshots on supported Copilot+ PCs.", "HKLM",r"Software\Policies\Microsoft\Windows\WindowsAI","DisableAIDataAnalysis",1),
        policy("rtc_utc","Use UTC for the hardware clock","Windows will interpret the RTC as UTC after restart. Coordinate this with the other OS on dual-boot systems.", "HKLM",r"SYSTEM\CurrentControlSet\Control\TimeZoneInformation","RealTimeIsUniversal",1),
        policy("repair_task_manager","Allow Task Manager","Allow Task Manager in the current user's local policy. Organization policies may take precedence.", "HKCU",SYSTEM,"DisableTaskMgr",0),
        policy("repair_cmd","Allow Command Prompt","Allow Command Prompt in the current user's local policy.", "HKCU",r"Software\Policies\Microsoft\Windows\System","DisableCMD",0),
        policy("repair_regedit","Allow Registry Editor","Allow Registry Editor in the current user's local policy.", "HKCU",SYSTEM,"DisableRegistryTools",0),
        policy("repair_control_panel","Allow Control Panel","Allow Control Panel and Windows Settings in the current user's local policy.", "HKCU",EXPLORER,"NoControlPanel",0),
        policy("explorer_blocklist_on","Enforce Explorer's application blocklist","Explorer will refuse all executable names on this user's DisallowRun list, including existing entries. This is not a system-wide application control policy.", "HKCU",EXPLORER,"DisallowRun",1),
    ]
}
