pub mod chirper;
pub mod discord_rpc;
pub mod friendo_voice;
pub mod platform_stats;
pub mod player;
pub mod win_notifs;

pub use chirper::{catalog as chirper_catalog, get_chirper, ChirperDef};
pub use discord_rpc::DiscordRpcManager;
pub use friendo_voice::{
    extract_netplay_invite, format_netplay_invite, FriendoVoiceManager, GatewayCommand,
    SendMessageOptions, SpacebarUser, VoiceTokenResponse, VAULT_TOKEN_KEY,
};
pub use win_notifs::{
    read_recent_windows_toasts, read_windows_toast_status, DashNotificationRateLimiter,
    NotificationHub, WindowsNotifBridgeStatus,
};
