use crate::db::Database;
use crate::models::{
    DashNotification, DirectMessage, FriendEntry, ShellSettings, SocialProfile, VoiceCallState,
    VoiceParticipant,
};
use crate::social::chirper;
use crate::social::win_notifs::NotificationHub;
use crate::vault::SecretVault;
use anyhow::{bail, Context, Result};
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use reqwest::Client;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::Emitter;
use tokio::sync::mpsc;
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{
        client::IntoClientRequest,
        handshake::client::Request as WsRequest,
        http::header::{HeaderValue, USER_AGENT},
        protocol::WebSocketConfig,
        Message as WsMsg,
    },
};

pub const VAULT_TOKEN_KEY: &str = "friendo_voice_token";
pub const DEFAULT_SPACEBAR_API: &str = "https://150-230-87-223.sslip.io/api/v9";
pub const DEFAULT_SPACEBAR_GATEWAY: &str = "wss://150-230-87-223.sslip.io/?encoding=json&v=9";
pub const DEFAULT_FRIENDO_VOZ_BASE: &str = "https://friendo.137-131-179-91.sslip.io";
const GATEWAY_USER_AGENT: &str = "FriendoLauncher/1.0 (Windows)";
const CONNECT_TIMEOUT_SECS: u64 = 15;
const READY_TIMEOUT_SECS: u64 = 15;

fn null_as_default<'de, D, T>(d: D) -> std::result::Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

fn vec_lossy<'de, D, T>(d: D) -> std::result::Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let Some(raw_items) = Option::<Vec<serde_json::Value>>::deserialize(d)? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(raw_items.len());
    for item in raw_items {
        if let Ok(parsed) = serde_json::from_value::<T>(item) {
            out.push(parsed);
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SpacebarUser {
    #[serde(deserialize_with = "null_as_default")]
    pub id: String,
    #[serde(deserialize_with = "null_as_default")]
    pub username: String,
    pub global_name: Option<String>,
    pub avatar: Option<String>,
    pub bio: Option<String>,
}

impl SpacebarUser {
    pub fn display_name(&self) -> String {
        if let Some(g) = self.global_name.as_deref() {
            let trimmed = g.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        if !self.username.trim().is_empty() {
            return self.username.clone();
        }
        if !self.id.is_empty() {
            return self.id.clone();
        }
        "Amigo Friendo".to_string()
    }

    pub fn avatar_url(&self, api_url: &str) -> Option<String> {
        let hash = self.avatar.as_deref()?.trim();
        if hash.is_empty() {
            return None;
        }
        if hash.starts_with("http://") || hash.starts_with("https://") {
            return Some(hash.to_string());
        }
        let origin = api_origin(api_url);
        let ext = if hash.starts_with("a_") { "gif" } else { "png" };
        Some(format!("{origin}/avatars/{}/{hash}.{ext}", self.id))
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SpacebarRelationship {
    #[serde(deserialize_with = "null_as_default")]
    pub id: String,
    #[serde(rename = "type", deserialize_with = "null_as_default")]
    pub kind: i32,
    pub user: Option<SpacebarUser>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SpacebarChannel {
    #[serde(deserialize_with = "null_as_default")]
    pub id: String,
    pub guild_id: Option<String>,
    pub name: Option<String>,
    #[serde(rename = "type", deserialize_with = "null_as_default")]
    pub kind: i32,
    #[serde(deserialize_with = "vec_lossy")]
    pub recipients: Vec<SpacebarUser>,
    #[serde(deserialize_with = "vec_lossy")]
    pub recipient_ids: Vec<String>,
}

// A local "dm:<user>" placeholder is not a Spacebar channel. Never publish a
// private room address into an unverified channel returned by the DM endpoint.
fn verified_dm_id(channel: SpacebarChannel, recipient: &str) -> Result<String> {
    let matches = channel.recipients.iter().any(|u| u.id == recipient)
        || channel.recipient_ids.iter().any(|id| id == recipient);
    if channel.kind != 1 || !matches || !valid_voice_id(&channel.id) {
        bail!("{}", crate::i18n::msg("err.social.dm_unconfirmed"));
    }
    Ok(channel.id)
}

fn valid_voice_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FirstDm {
    owner_id: String,
    friend_id: String,
    channel_id: String,
}

// Spacebar opens the recipient's DM with CHANNEL_CREATE before MESSAGE_CREATE.
// A message alone cannot prove this: the same friend can post in a shared room.
fn bind_first_dm(
    channel: &SpacebarChannel,
    owner: &str,
    active_user: Option<&str>,
    friends: &mut HashMap<String, FriendEntry>,
) -> Option<FirstDm> {
    if active_user != Some(owner) || !valid_voice_id(owner)
        || channel.kind != 1 || channel.guild_id.is_some() || !valid_voice_id(&channel.id)
    {
        return None;
    }
    let mut ids = channel.recipients.iter().map(|u| u.id.as_str())
        .chain(channel.recipient_ids.iter().map(String::as_str));
    let peer = ids.next()?;
    if peer == owner || !valid_voice_id(peer) || ids.any(|other| other != peer) {
        return None;
    }
    let friend = friends.get_mut(peer)?;
    if friend.channel_id.is_some() {
        return None;
    }
    friend.channel_id = Some(channel.id.clone());
    Some(FirstDm {
        owner_id: owner.to_owned(),
        friend_id: peer.to_owned(),
        channel_id: channel.id.clone(),
    })
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SpacebarAttachment {
    #[serde(deserialize_with = "null_as_default")]
    pub id: String,
    #[serde(deserialize_with = "null_as_default")]
    pub filename: String,
    #[serde(deserialize_with = "null_as_default")]
    pub url: String,
    pub content_type: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SpacebarMessage {
    #[serde(deserialize_with = "null_as_default")]
    pub id: String,
    #[serde(deserialize_with = "null_as_default")]
    pub channel_id: String,
    #[serde(deserialize_with = "null_as_default")]
    pub author: SpacebarUser,
    #[serde(deserialize_with = "null_as_default")]
    pub content: String,
    #[serde(deserialize_with = "null_as_default")]
    pub timestamp: String,
    #[serde(deserialize_with = "vec_lossy")]
    pub attachments: Vec<SpacebarAttachment>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct SpacebarActivity {
    #[serde(deserialize_with = "null_as_default")]
    name: String,
    #[serde(rename = "type", deserialize_with = "null_as_default")]
    kind: u8,
    details: Option<String>,
    state: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct SpacebarPresencePayload {
    user: Option<SpacebarUser>,
    #[serde(deserialize_with = "null_as_default")]
    status: String,
    #[serde(deserialize_with = "vec_lossy")]
    activities: Vec<SpacebarActivity>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct SpacebarVoiceState {
    guild_id: Option<String>,
    channel_id: Option<String>,
    #[serde(deserialize_with = "null_as_default")]
    user_id: String,
    #[serde(deserialize_with = "null_as_default")]
    self_mute: bool,
    #[serde(deserialize_with = "null_as_default")]
    self_deaf: bool,
    /// Guild member sent with the state (name of someone who is not a friend).
    member: Option<SpacebarVoiceMember>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct SpacebarVoiceMember {
    nick: Option<String>,
    user: Option<SpacebarUser>,
}

/// `READY_SUPPLEMENTAL`: Friendo Voice sends who is already in each voice room here,
/// not in `READY` (the Friendo Voice app reads it the same way).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct SpacebarReadySupplemental {
    #[serde(deserialize_with = "vec_lossy")]
    guilds: Vec<SpacebarSupplementalGuild>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct SpacebarSupplementalGuild {
    #[serde(deserialize_with = "vec_lossy")]
    voice_states: Vec<SpacebarVoiceState>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct SpacebarReadyPayload {
    #[serde(deserialize_with = "null_as_default")]
    session_id: String,
    resume_gateway_url: Option<String>,
    #[serde(deserialize_with = "null_as_default")]
    user: SpacebarUser,
    #[serde(deserialize_with = "vec_lossy")]
    private_channels: Vec<SpacebarChannel>,
    #[serde(deserialize_with = "vec_lossy")]
    relationships: Vec<SpacebarRelationship>,
    #[serde(deserialize_with = "vec_lossy")]
    presences: Vec<SpacebarPresencePayload>,
    #[serde(deserialize_with = "vec_lossy")]
    guilds: Vec<SpacebarGuild>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SpacebarGuildChannel {
    #[serde(deserialize_with = "null_as_default")]
    pub id: String,
    pub guild_id: Option<String>,
    pub name: Option<String>,
    #[serde(rename = "type", deserialize_with = "null_as_default")]
    pub kind: i32,
    pub parent_id: Option<String>,
    #[serde(deserialize_with = "null_as_default")]
    pub position: i32,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SpacebarGuild {
    #[serde(deserialize_with = "null_as_default")]
    pub id: String,
    #[serde(deserialize_with = "null_as_default")]
    pub name: String,
    pub icon: Option<String>,
    #[serde(deserialize_with = "vec_lossy")]
    pub channels: Vec<SpacebarGuildChannel>,
    #[serde(deserialize_with = "vec_lossy")]
    voice_states: Vec<SpacebarVoiceState>,
}

/// A Friendo Voice server ("guild") as the launcher lists it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GuildSummary {
    pub id: String,
    pub name: String,
    pub icon_url: Option<String>,
}

/// Someone in a voice room.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VoiceMember {
    pub user_id: String,
    pub name: String,
    pub avatar_url: Option<String>,
    pub muted: bool,
    pub deafened: bool,
}

/// A text channel, voice room or category of a server.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GuildChannel {
    pub id: String,
    pub guild_id: String,
    pub name: String,
    /// "text" | "voice" | "category"
    pub kind: String,
    pub parent_id: Option<String>,
    pub position: i32,
    pub members: Vec<VoiceMember>,
}

#[derive(Debug, Clone, Default)]
struct RoomPresence {
    user_id: String,
    muted: bool,
    deafened: bool,
    /// Name and avatar sent with the voice state, for people who are not friends.
    name: Option<String>,
    avatar_url: Option<String>,
}

/// How a room member is shown: a friend's profile, the user, the name the server sent, or "Alguém".
fn room_member_view(
    m: &RoomPresence,
    friends: &HashMap<String, FriendEntry>,
    me: Option<&SpacebarUser>,
    names: &HashMap<String, UserName>,
) -> VoiceMember {
    let cached = names.get(&m.user_id);
    let (name, avatar) = match (friends.get(&m.user_id), me) {
        (Some(f), _) => (f.display_name.clone(), f.avatar_url.clone().or_else(|| m.avatar_url.clone())),
        (None, Some(u)) if u.id == m.user_id => (u.display_name(), m.avatar_url.clone()),
        _ => (
            m.name.clone().or_else(|| cached.map(|c| c.name.clone())).unwrap_or_else(|| "Alguém".to_string()),
            m.avatar_url.clone().or_else(|| cached.and_then(|c| c.avatar_url.clone())),
        ),
    };
    VoiceMember { user_id: m.user_id.clone(), name, avatar_url: avatar, muted: m.muted, deafened: m.deafened }
}

/// Name and avatar of someone who is not a friend, fetched from `/users/{id}/profile`
/// (voice states from the Friendo Voice server carry only the user id).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UserName {
    pub name: String,
    pub avatar_url: Option<String>,
}

/// Every occupied room with its members as the screens show them.
fn rooms_view(
    rooms: &HashMap<String, Vec<RoomPresence>>,
    friends: &HashMap<String, FriendEntry>,
    me: Option<&SpacebarUser>,
    names: &HashMap<String, UserName>,
) -> HashMap<String, Vec<VoiceMember>> {
    rooms
        .iter()
        .map(|(ch, members)| (ch.clone(), members.iter().map(|m| room_member_view(m, friends, me, names)).collect()))
        .collect()
}

/// Room members with no name yet: not a friend, not the user, no name from the
/// server and not in the cache. These get a `/users/{id}/profile` lookup.
fn unnamed_room_users(
    rooms: &HashMap<String, Vec<RoomPresence>>,
    friends: &HashMap<String, FriendEntry>,
    me: Option<&SpacebarUser>,
    names: &HashMap<String, UserName>,
) -> Vec<String> {
    let mut out: Vec<String> = rooms
        .values()
        .flatten()
        .filter(|m| m.name.is_none())
        .filter(|m| !friends.contains_key(&m.user_id) && !names.contains_key(&m.user_id))
        .filter(|m| me.map_or(true, |u| u.id != m.user_id))
        .map(|m| m.user_id.clone())
        .collect();
    out.sort();
    out.dedup();
    out
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct SpacebarProfile {
    user: Option<SpacebarUser>,
    guild_member: Option<SpacebarVoiceMember>,
}

/// Name for a user id, the way the Friendo Voice app resolves it (`GET /users/{id}/profile`).
async fn fetch_user_name(http: &Client, api_base: &str, token: &str, user_id: &str) -> Option<UserName> {
    let res = http
        .get(format!("{api_base}/users/{user_id}/profile"))
        .header("Authorization", token)
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let p: SpacebarProfile = res.json().await.ok()?;
    let nick = p.guild_member.and_then(|g| g.nick).filter(|n| !n.trim().is_empty());
    let user = p.user?;
    Some(UserName { name: nick.unwrap_or_else(|| user.display_name()), avatar_url: user.avatar_url(api_base) })
}

/// Spacebar/Discord channel type → launcher kind. Others (threads, DMs...) are skipped.
pub fn channel_kind(kind: i32) -> Option<&'static str> {
    match kind {
        0 | 5 | 15 => Some("text"),
        2 | 13 => Some("voice"),
        4 => Some("category"),
        _ => None,
    }
}

/// Orders channels the way the Friendo Voice app does: categories by position,
/// channels without a category first, then each category's channels
/// (text before voice, then by position).
pub fn order_channels(mut list: Vec<GuildChannel>) -> Vec<GuildChannel> {
    let cat_pos: HashMap<String, i32> = list
        .iter()
        .filter(|c| c.kind == "category")
        .map(|c| (c.id.clone(), c.position))
        .collect();
    let rank = |c: &GuildChannel| -> (i32, i32, i32, i32) {
        let group = match (&c.parent_id, c.kind.as_str()) {
            (_, "category") => cat_pos.get(&c.id).copied().unwrap_or(0),
            (Some(p), _) => cat_pos.get(p).copied().unwrap_or(-1),
            (None, _) => -1,
        };
        let is_cat = if c.kind == "category" { 0 } else { 1 };
        let kind = if c.kind == "voice" { 1 } else { 0 };
        (group, is_cat, kind, c.position)
    };
    list.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.name.cmp(&b.name)));
    list
}

/// Applies one VOICE_STATE_UPDATE to the room map: the user leaves every room
/// and joins `channel_id` (None = left voice).
fn apply_voice_state(rooms: &mut HashMap<String, Vec<RoomPresence>>, vs: &SpacebarVoiceState, api_url: &str) {
    for members in rooms.values_mut() {
        members.retain(|m| m.user_id != vs.user_id);
    }
    rooms.retain(|_, m| !m.is_empty());
    if let Some(ch) = vs.channel_id.as_ref().filter(|c| !c.is_empty()) {
        rooms.entry(ch.clone()).or_default().push(RoomPresence {
            user_id: vs.user_id.clone(),
            muted: vs.self_mute,
            deafened: vs.self_deaf,
            name: vs.member.as_ref().and_then(|mb| {
                mb.nick
                    .clone()
                    .filter(|n| !n.trim().is_empty())
                    .or_else(|| mb.user.as_ref().map(|u| u.display_name()))
            }),
            avatar_url: vs.member.as_ref().and_then(|mb| mb.user.as_ref()).and_then(|u| u.avatar_url(api_url)),
        });
    }
}

/// What a refused `/voz/token` means for the person: 404 is not "you may not",
/// it is the voice service missing behind the site (the site's own 404 page answers).
pub fn voice_token_error(status: u16) -> String {
    match status {
        401 => crate::i18n::msg("err.social.voice_token_401"),
        403 => crate::i18n::msg("err.social.voice_token_403"),
        404 | 502 | 503 | 504 => crate::i18n::msg_params(
            "err.social.voice_token_unavailable",
            serde_json::json!({ "status": status }),
        ),
        _ => crate::i18n::msg_params(
            "err.social.voice_token_refused",
            serde_json::json!({ "status": status }),
        ),
    }
}

fn guild_icon_url(api_url: &str, guild_id: &str, icon: Option<&str>) -> Option<String> {
    let hash = icon.filter(|h| !h.is_empty())?;
    Some(format!("{}/icons/{guild_id}/{hash}.png", api_origin(api_url)))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceTokenResponse {
    pub token: String,
    pub url: String,
}

#[derive(Debug, Clone)]
pub enum GatewayCommand {
    UpdatePresence {
        status: String,
        activity_name: Option<String>,
        /// 0 = Playing, 2 = Listening, 3 = Watching
        activity_type: u8,
    },
    VoiceState {
        guild_id: Option<String>,
        channel_id: Option<String>,
        self_mute: bool,
        self_deaf: bool,
        self_video: bool,
    },
    Shutdown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendMessageOptions {
    pub channel_id: String,
    pub content: String,
    /// Optional data URL (`data:image/png;base64,...`) from Pictoverse canvas.
    pub sketch_data_url: Option<String>,
    /// Optional Netplay room code (`ABCD-1234`) embedded as invite metadata.
    pub netplay_room_code: Option<String>,
    pub netplay_game_title: Option<String>,
}

#[derive(Deserialize)]
struct RawGatewayPacket {
    op: u8,
    #[serde(default)]
    t: Option<String>,
    #[serde(default)]
    s: Option<i64>,
    #[serde(default)]
    d: serde_json::Value,
}

pub struct FriendoVoiceManager {
    http: Client,
    current_user: Arc<Mutex<Option<SpacebarUser>>>,
    friends_cache: Arc<Mutex<HashMap<String, FriendEntry>>>,
    gateway_connected: Arc<AtomicBool>,
    gateway_tx: Mutex<Option<mpsc::UnboundedSender<GatewayCommand>>>,
    voice_state: Arc<Mutex<VoiceCallState>>,
    active_voice_guild_id: Arc<Mutex<Option<String>>>,
    active_voice_channel_id: Arc<Mutex<Option<String>>>,
    /// Bumped on every join/leave/logout: discards a `join_voice_channel` whose token fetch finished after a leave or newer join.
    voice_op_gen: AtomicU64,
    /// Who is in which voice room (channel id → members), from READY + VOICE_STATE_UPDATE.
    voice_rooms: Arc<Mutex<HashMap<String, Vec<RoomPresence>>>>,
    /// Servers from READY (fallback when the REST list fails).
    guild_cache: Arc<Mutex<Vec<GuildSummary>>>,
    /// Names of room members who are not friends (user id → name), see `fetch_user_name`.
    user_names: Arc<Mutex<HashMap<String, UserName>>>,
}

impl FriendoVoiceManager {
    pub fn new() -> Result<Self> {
        let http = Client::builder()
            .timeout(Duration::from_secs(20))
            .user_agent(GATEWAY_USER_AGENT)
            .build()?;
        Ok(Self {
            http,
            current_user: Arc::new(Mutex::new(None)),
            friends_cache: Arc::new(Mutex::new(HashMap::new())),
            gateway_connected: Arc::new(AtomicBool::new(false)),
            gateway_tx: Mutex::new(None),
            voice_state: Arc::new(Mutex::new(VoiceCallState::default())),
            active_voice_guild_id: Arc::new(Mutex::new(None)),
            active_voice_channel_id: Arc::new(Mutex::new(None)),
            voice_op_gen: AtomicU64::new(0),
            voice_rooms: Arc::new(Mutex::new(HashMap::new())),
            guild_cache: Arc::new(Mutex::new(Vec::new())),
            user_names: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    pub fn has_identity(&self) -> bool {
        self.current_user.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_some()
    }

    pub fn is_connected(&self) -> bool {
        self.gateway_connected.load(Ordering::Relaxed)
            || self.current_user.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_some()
    }

    /// Logs in against Spacebar API v9 (`POST /auth/login`) and stores the token
    /// exclusively inside the Windows DPAPI `SecretVault` (`friendo_voice_token`).
    pub async fn login(
        &self,
        api_url: &str,
        email: &str,
        password: &str,
        vault: &SecretVault,
    ) -> Result<SpacebarUser> {
        #[derive(Serialize)]
        struct LoginBody<'a> {
            login: &'a str,
            password: &'a str,
        }
        #[derive(Deserialize)]
        struct LoginResp {
            token: Option<String>,
            message: Option<String>,
        }

        let base = require_api_base(api_url)?;
        let url = format!("{base}/auth/login");
        let res = self
            .http
            .post(&url)
            .json(&LoginBody {
                login: email.trim(),
                password,
            })
            .send()
            .await
            .context("falha ao conectar ao servidor Friendo Voice")?;

        let status = res.status();
        let text = res.text().await.unwrap_or_default();
        if !status.is_success() {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(m) = v
                    .pointer("/errors/login/_errors/0/message")
                    .or_else(|| v.pointer("/errors/password/_errors/0/message"))
                    .or_else(|| v.get("message"))
                    .and_then(|x| x.as_str())
                {
                    bail!("{m}");
                }
            }
            bail!("login Friendo Voice recusado (HTTP {status})");
        }

        let parsed: LoginResp =
            serde_json::from_str(&text).context("resposta de login inválida do Friendo Voice")?;
        let token = parsed
            .token
            .filter(|t| !t.is_empty())
            .ok_or_else(|| anyhow::anyhow!(parsed.message.unwrap_or_else(|| "token ausente".into())))?;

        let me = self.get_me(&base, &token).await?;
        vault.set_secret(VAULT_TOKEN_KEY, &token)?;
        *self.current_user.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(me.clone());
        Ok(me)
    }

    pub fn logout(&self, vault: &SecretVault) -> Result<()> {
        self.voice_op_gen.fetch_add(1, Ordering::SeqCst);
        self.stop_gateway();
        vault.set_secret(VAULT_TOKEN_KEY, "")?;
        *self.current_user.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        self.gateway_connected.store(false, Ordering::Relaxed);
        *self.voice_state.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = VoiceCallState::default();
        Ok(())
    }

    pub fn load_token(&self, vault: &SecretVault) -> Option<String> {
        vault
            .get_secret(VAULT_TOKEN_KEY)
            .ok()
            .flatten()
            .filter(|t| !t.trim().is_empty())
    }

    pub async fn get_me(&self, api_url: &str, token: &str) -> Result<SpacebarUser> {
        let base = require_api_base(api_url)?;
        let url = format!("{base}/users/@me");
        let res = self
            .http
            .get(&url)
            .header("Authorization", token)
            .send()
            .await
            .context("falha ao consultar perfil @me")?;
        if !res.status().is_success() {
            bail!(
                "{}",
                crate::i18n::msg_params(
                    "err.social.session_expired",
                    serde_json::json!({ "status": res.status().as_u16() })
                )
            );
        }
        let user: SpacebarUser = res.json().await?;
        *self.current_user.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(user.clone());
        Ok(user)
    }

    pub async fn get_relationships(
        &self,
        api_url: &str,
        token: &str,
    ) -> Result<Vec<SpacebarRelationship>> {
        let base = require_api_base(api_url)?;
        let url = format!("{base}/users/@me/relationships");
        let res = self
            .http
            .get(&url)
            .header("Authorization", token)
            .send()
            .await?;
        if !res.status().is_success() {
            bail!("erro ao listar amigos (HTTP {})", res.status());
        }
        Ok(res.json().await?)
    }

    pub async fn get_dm_channels(
        &self,
        api_url: &str,
        token: &str,
    ) -> Result<Vec<SpacebarChannel>> {
        let base = require_api_base(api_url)?;
        let url = format!("{base}/users/@me/channels");
        let res = self
            .http
            .get(&url)
            .header("Authorization", token)
            .send()
            .await?;
        if !res.status().is_success() {
            bail!("erro ao listar canais DM (HTTP {})", res.status());
        }
        Ok(res.json().await?)
    }

    pub async fn open_dm_channel(
        &self,
        api_url: &str,
        token: &str,
        recipient_id: &str,
    ) -> Result<SpacebarChannel> {
        let base = require_api_base(api_url)?;
        let url = format!("{base}/users/@me/channels");
        let body = serde_json::json!({
            "recipient_id": recipient_id,
            "recipients": [recipient_id],
        });
        let res = self
            .http
            .post(&url)
            .header("Authorization", token)
            .json(&body)
            .send()
            .await?;
        if !res.status().is_success() {
            bail!("erro ao abrir DM (HTTP {})", res.status());
        }
        Ok(res.json().await?)
    }

    pub async fn get_channel_messages(
        &self,
        api_url: &str,
        token: &str,
        channel_id: &str,
        limit: u32,
    ) -> Result<Vec<DirectMessage>> {
        let base = require_api_base(api_url)?;
        let url = format!("{base}/channels/{channel_id}/messages?limit={limit}");
        let res = self
            .http
            .get(&url)
            .header("Authorization", token)
            .send()
            .await?;
        if !res.status().is_success() {
            bail!("erro ao carregar mensagens (HTTP {})", res.status());
        }
        let mut raw: Vec<SpacebarMessage> = res.json().await?;
        raw.reverse(); // Spacebar returns newest first; display chronologically
        Ok(raw
            .into_iter()
            .map(|m| spacebar_msg_to_dm(m, &base))
            .collect())
    }

    /// Sends a message to a Spacebar DM/channel with optional Pictoverse PNG sketch
    /// (attempting Spacebar `/attachments` slot PUT first, then multipart fallback)
    /// and optional Netplay room invite metadata. Falls back to local SQLite persistence
    /// when offline for chat and Pictoverse only. Invitations require a server receipt.
    pub async fn send_message(
        &self,
        db: &Database,
        vault: &SecretVault,
        settings: &ShellSettings,
        opts: &SendMessageOptions,
    ) -> Result<DirectMessage> {
        let mut final_content = opts.content.trim().to_string();
        let invite = opts.netplay_room_code.as_deref().map(str::trim);
        if let Some(code) = invite {
            if code.is_empty() {
                bail!("{}", crate::i18n::msg("err.social.invite_empty"));
            }
            let game_title = opts
                .netplay_game_title
                .as_deref()
                .unwrap_or("Friendo Play");
            let tag = format_netplay_invite(code, game_title);
            if !final_content.contains(&tag) {
                if !final_content.is_empty() {
                    final_content.push('\n');
                }
                final_content.push_str(&tag);
            }
        }

        let now_ms = chrono::Utc::now().timestamp_millis();
        let token_opt = self.load_token(vault);
        let sender_user_id = self
            .current_user
            .lock()
            .ok()
            .and_then(|u| u.as_ref().map(|x| x.id.clone()));

        if let Some(token) = token_opt {
            let base = normalize_api_base(&settings.friendo_voice_api_url);
            if !base.is_empty() {
                let mut channel_id = opts.channel_id.clone();
                if invite.is_some() {
                    if let Some(recipient) = opts.channel_id.strip_prefix("dm:") {
                        if !valid_voice_id(recipient) {
                            bail!("{}", crate::i18n::msg("err.social.invite_bad_recipient"));
                        }
                        // Do not create DMs while browsing or focusing a friend.
                        let dm = self.open_dm_channel(&base, &token, recipient).await
                            .context(crate::i18n::msg("err.social.dm_open_failed"))?;
                        channel_id = verified_dm_id(dm, recipient)?;
                    } else if !valid_voice_id(&channel_id) {
                        bail!("{}", crate::i18n::msg("err.social.invite_bad_channel"));
                    }
                }
                let sent_res = if let Some(data_url) = opts
                    .sketch_data_url
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                {
                    let png_bytes = decode_data_url_png(data_url)?;
                    self.send_message_with_sketch(
                        &base,
                        &token,
                        &channel_id,
                        &final_content,
                        png_bytes,
                        opts.netplay_room_code.as_deref(),
                        opts.netplay_game_title.as_deref(),
                    )
                    .await
                } else {
                    self.send_text_message(
                        &base,
                        &token,
                        &channel_id,
                        &final_content,
                        opts.netplay_room_code.as_deref(),
                        opts.netplay_game_title.as_deref(),
                    )
                    .await
                };

                if let Ok(mut dm) = sent_res {
                    if let Some(code) = invite {
                        if dm.id.trim().is_empty()
                            || dm.channel_id != channel_id
                            || !dm.netplay_room_code.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(code))
                        {
                            bail!("{}", crate::i18n::msg("err.social.invite_unconfirmed"));
                        }
                        if let Some(recipient) = opts.channel_id.strip_prefix("dm:") {
                            let active_user_id = self
                                .current_user
                                .lock()
                                .ok()
                                .and_then(|u| u.as_ref().map(|x| x.id.clone()));
                            // Never write the resolved DM channel into another account's cache after an account switch.
                            if sender_user_id.is_some() && active_user_id == sender_user_id {
                                if let Ok(mut friends) = self.friends_cache.lock() {
                                    if let Some(friend) = friends.get_mut(recipient) {
                                        friend.channel_id = Some(channel_id);
                                    }
                                }
                            }
                        }
                    }
                    if dm.sketch_data_url.is_none() {
                        dm.sketch_data_url = opts.sketch_data_url.clone();
                    }
                    let _ = db.save_chat_message(&dm);
                    return Ok(dm);
                }
                if invite.is_some() {
                    bail!("{}", crate::i18n::msg("err.social.invite_unconfirmed"));
                }
            }
        }

        if invite.is_some() {
            bail!("{}", crate::i18n::msg("err.social.invite_login_required"));
        }

        // Graceful offline local persistence
        let (author_id, author_name) = {
            let guard = self.current_user.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            match guard.as_ref() {
                Some(u) => (u.id.clone(), u.display_name()),
                None => ("local_self".to_string(), settings.profile_display_name.clone()),
            }
        };
        let dm = DirectMessage {
            id: format!("local_{}", uuid::Uuid::new_v4()),
            channel_id: opts.channel_id.clone(),
            author_id,
            author_name,
            author_avatar: settings.profile_avatar_path.clone(),
            content: final_content,
            sketch_data_url: opts.sketch_data_url.clone(),
            netplay_room_code: opts.netplay_room_code.clone(),
            netplay_game_title: opts.netplay_game_title.clone(),
            timestamp: now_ms,
            reactions: Vec::new(),
        };
        db.save_chat_message(&dm)?;
        Ok(dm)
    }

    async fn send_text_message(
        &self,
        base: &str,
        token: &str,
        channel_id: &str,
        content: &str,
        netplay_room_code: Option<&str>,
        netplay_game_title: Option<&str>,
    ) -> Result<DirectMessage> {
        let nonce = format!("{}", chrono::Utc::now().timestamp_millis());
        let url = format!("{base}/channels/{channel_id}/messages");
        let mut body = serde_json::json!({
            "content": content,
            "nonce": nonce,
        });
        if let Some(code) = netplay_room_code.filter(|s| !s.is_empty()) {
            let game = netplay_game_title.unwrap_or("Friendo Play");
            // Imported game names are not instructions to ping users or roles.
            body["allowed_mentions"] = serde_json::json!({ "parse": [] });
            body["embeds"] = serde_json::json!([{
                "title": format!("Convite Friendo Play — {game}"),
                "description": format!("Código da sala: **{code}**"),
                "color": 0xd9384a
            }]);
        }
        let res = self
            .http
            .post(&url)
            .header("Authorization", token)
            .json(&body)
            .send()
            .await?;
        if !res.status().is_success() {
            bail!("erro ao enviar mensagem (HTTP {})", res.status());
        }
        let msg: SpacebarMessage = res.json().await?;
        Ok(spacebar_msg_to_dm(msg, base))
    }

    #[allow(clippy::too_many_arguments)]
    async fn send_message_with_sketch(
        &self,
        base: &str,
        token: &str,
        channel_id: &str,
        content: &str,
        png_bytes: Vec<u8>,
        netplay_room_code: Option<&str>,
        netplay_game_title: Option<&str>,
    ) -> Result<DirectMessage> {
        let filename = format!(
            "pictoverse_{}.png",
            chrono::Utc::now().timestamp_millis()
        );

        #[derive(Serialize)]
        struct FileReq<'a> {
            file_size: usize,
            filename: &'a str,
            id: &'a str,
        }
        #[derive(Serialize)]
        struct AttachReq<'a> {
            files: Vec<FileReq<'a>>,
        }
        #[derive(Deserialize)]
        struct AttachSlot {
            id: String,
            upload_url: String,
            upload_filename: String,
        }
        #[derive(Deserialize)]
        struct AttachResp {
            attachments: Vec<AttachSlot>,
        }

        // First try Spacebar /attachments pre-signed upload flow (matching Friendo Voice Lite)
        let attach_url = format!("{base}/channels/{channel_id}/attachments");
        let attach_res = self
            .http
            .post(&attach_url)
            .header("Authorization", token)
            .json(&AttachReq {
                files: vec![FileReq {
                    file_size: png_bytes.len(),
                    filename: &filename,
                    id: "0",
                }],
            })
            .send()
            .await;

        if let Ok(resp) = attach_res {
            if resp.status().is_success() {
                if let Ok(parsed) = resp.json::<AttachResp>().await {
                    if let Some(slot) = parsed.attachments.into_iter().next() {
                        let put = self
                            .http
                            .put(&slot.upload_url)
                            .header("Authorization", token)
                            .header("Content-Type", "image/png")
                            .body(png_bytes.clone())
                            .send()
                            .await?;
                        if put.status().is_success() {
                            let mut body = serde_json::json!({
                                "content": content,
                                "nonce": format!("{}", chrono::Utc::now().timestamp_millis()),
                                "attachments": [{
                                    "id": slot.id,
                                    "filename": filename,
                                    "uploaded_filename": slot.upload_filename
                                }]
                            });
                            if let Some(code) = netplay_room_code.filter(|s| !s.is_empty()) {
                                let game = netplay_game_title.unwrap_or("Friendo Play");
                                body["allowed_mentions"] = serde_json::json!({ "parse": [] });
                                body["embeds"] = serde_json::json!([{
                                    "title": format!("Convite Friendo Play — {game}"),
                                    "description": format!("Código da sala: **{code}**"),
                                    "color": 0xd9384a
                                }]);
                            }
                            let msg_url = format!("{base}/channels/{channel_id}/messages");
                            let sent = self
                                .http
                                .post(&msg_url)
                                .header("Authorization", token)
                                .json(&body)
                                .send()
                                .await?;
                            if sent.status().is_success() {
                                let msg: SpacebarMessage = sent.json().await?;
                                return Ok(spacebar_msg_to_dm(msg, base));
                            }
                        }
                    }
                }
            }
        }

        // Standard multipart fallback (`payload_json` + `files[0]`)
        let part = reqwest::multipart::Part::bytes(png_bytes)
            .file_name(filename)
            .mime_str("image/png")
            .context("mime inválido")?;
        let mut payload_val = serde_json::json!({ "content": content });
        if netplay_room_code.filter(|s| !s.is_empty()).is_some() {
            payload_val["allowed_mentions"] = serde_json::json!({ "parse": [] });
        }
        let payload = payload_val.to_string();
        let form = reqwest::multipart::Form::new()
            .text("payload_json", payload)
            .part("files[0]", part);
        let msg_url = format!("{base}/channels/{channel_id}/messages");
        let sent = self
            .http
            .post(&msg_url)
            .header("Authorization", token)
            .multipart(form)
            .send()
            .await?;
        if !sent.status().is_success() {
            bail!("falha ao enviar Pictoverse (HTTP {})", sent.status());
        }
        let msg: SpacebarMessage = sent.json().await?;
        Ok(spacebar_msg_to_dm(msg, base))
    }

    /// Fetches a LiveKit voice room JWT + WebSocket URL from `settings.friendo_voice_media_url` (`FRIENDO_VOZ_BASE`).
    pub async fn fetch_voice_token(
        &self,
        media_url: &str,
        token: &str,
        channel_id: &str,
        kind: Option<&str>,
    ) -> Result<VoiceTokenResponse> {
        let base = require_media_base(media_url)?;
        let url = format!("{base}/voz/token");
        let body = serde_json::json!({
            "channel_id": channel_id,
            "kind": kind,
        });
        let res = self
            .http
            .post(&url)
            .header("Authorization", token)
            .json(&body)
            .send()
            .await
            .context("falha ao pedir token de voz LiveKit")?;
        if !res.status().is_success() {
            bail!("{}", voice_token_error(res.status().as_u16()));
        }
        Ok(res.json().await?)
    }

    pub async fn get_live_participants(
        &self,
        media_url: &str,
        token: &str,
        channel_id: &str,
    ) -> Result<Vec<String>> {
        #[derive(Deserialize)]
        struct Resp {
            #[serde(default)]
            live: Vec<String>,
        }
        let base = media_url.trim().trim_end_matches('/');
        let base = if base.is_empty() {
            DEFAULT_FRIENDO_VOZ_BASE
        } else {
            base
        };
        if base.is_empty() {
            return Ok(Vec::new());
        }
        let url = format!("{base}/voz/ao-vivo/{channel_id}");
        let res = self
            .http
            .get(&url)
            .header("Authorization", token)
            .send()
            .await?;
        if !res.status().is_success() {
            return Ok(Vec::new());
        }
        let resp: Resp = res.json().await.unwrap_or(Resp { live: Vec::new() });
        Ok(resp.live)
    }

    /// Joins a Friendo Voice LiveKit room, notifies Spacebar Gateway (`OP 4`), and updates local `VoiceCallState`.
    pub async fn join_voice_channel(
        &self,
        vault: &SecretVault,
        settings: &ShellSettings,
        channel_id: &str,
        channel_name: &str,
        guild_id: Option<&str>,
    ) -> Result<(VoiceCallState, Option<VoiceTokenResponse>)> {
        let op = self.voice_op_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let token_resp = if let Some(token) = self.load_token(vault) {
            self.fetch_voice_token(&settings.friendo_voice_media_url, &token, channel_id, Some("voice"))
                .await
                .ok()
        } else {
            None
        };
        if self.voice_op_gen.load(Ordering::SeqCst) != op {
            return Ok((self.voice_state(), None));
        }

        let self_name = self
            .current_user
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map(SpacebarUser::display_name)
            .unwrap_or_else(|| settings.profile_display_name.clone());
        let self_id = self
            .current_user
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map(|u| u.id.clone())
            .unwrap_or_else(|| "local_self".into());

        let state = {
            let mut vs = self.voice_state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if vs.room_name.as_deref() != Some(channel_id) {
                vs.participants.clear();
            }
            vs.connected = true;
            vs.room_name = Some(channel_id.to_string());
            vs.channel_name = Some(channel_name.to_string());
            vs.muted = false;
            vs.deafened = false;
            if !vs.participants.iter().any(|p| p.id == self_id) {
                vs.participants.push(VoiceParticipant {
                    id: self_id,
                    name: self_name,
                    speaking: false,
                    muted: false,
                });
            }
            vs.clone()
        };

        *self.active_voice_guild_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = guild_id.map(|s| s.to_string());
        *self.active_voice_channel_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(channel_id.to_string());

        self.send_gateway_command(GatewayCommand::VoiceState {
            guild_id: guild_id.map(|s| s.to_string()),
            channel_id: Some(channel_id.to_string()),
            self_mute: false,
            self_deaf: false,
            self_video: false,
        });

        Ok((state, token_resp))
    }

    pub fn leave_voice_channel(&self) -> VoiceCallState {
        self.voice_op_gen.fetch_add(1, Ordering::SeqCst);
        let guild_id = self.active_voice_guild_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        *self.active_voice_channel_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;

        self.send_gateway_command(GatewayCommand::VoiceState {
            guild_id,
            channel_id: None,
            self_mute: false,
            self_deaf: false,
            self_video: false,
        });

        let mut vs = self.voice_state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *vs = VoiceCallState::default();
        vs.clone()
    }

    pub fn toggle_mute(&self) -> VoiceCallState {
        let guild_id = self.active_voice_guild_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let channel_id = self.active_voice_channel_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let state = {
            let mut vs = self.voice_state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            vs.muted = !vs.muted;
            if !vs.muted {
                vs.deafened = false;
            }
            let muted = vs.muted;
            if let Some(first) = vs.participants.first_mut() {
                first.muted = muted;
            }
            vs.clone()
        };
        if state.connected {
            self.send_gateway_command(GatewayCommand::VoiceState {
                guild_id,
                channel_id,
                self_mute: state.muted,
                self_deaf: state.deafened,
                self_video: false,
            });
        }
        state
    }

    pub fn toggle_deafen(&self) -> VoiceCallState {
        let guild_id = self.active_voice_guild_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let channel_id = self.active_voice_channel_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let state = {
            let mut vs = self.voice_state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            vs.deafened = !vs.deafened;
            if vs.deafened {
                vs.muted = true;
            }
            let muted = vs.muted;
            if let Some(first) = vs.participants.first_mut() {
                first.muted = muted;
            }
            vs.clone()
        };
        if state.connected {
            self.send_gateway_command(GatewayCommand::VoiceState {
                guild_id,
                channel_id,
                self_mute: state.muted,
                self_deaf: state.deafened,
                self_video: false,
            });
        }
        state
    }

    /// Servers the user is in (`GET /users/@me/guilds`, READY as fallback).
    pub async fn list_guilds(&self, api_url: &str, token: &str) -> Result<Vec<GuildSummary>> {
        let base = require_api_base(api_url)?;
        let res = self
            .http
            .get(format!("{base}/users/@me/guilds"))
            .header("Authorization", token)
            .send()
            .await;
        match res {
            Ok(r) if r.status().is_success() => {
                let raw: Vec<SpacebarGuild> = r.json().await?;
                let list: Vec<GuildSummary> = raw
                    .into_iter()
                    .map(|g| GuildSummary {
                        icon_url: guild_icon_url(api_url, &g.id, g.icon.as_deref()),
                        id: g.id,
                        name: g.name,
                    })
                    .collect();
                *self.guild_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = list.clone();
                Ok(list)
            }
            Ok(r) => {
                let cached = self.guild_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
                if cached.is_empty() {
                    bail!("erro ao listar servidores (HTTP {})", r.status());
                }
                Ok(cached)
            }
            Err(e) => {
                let cached = self.guild_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
                if cached.is_empty() {
                    return Err(e.into());
                }
                Ok(cached)
            }
        }
    }

    /// Channels of a server with the people in each voice room.
    pub async fn list_guild_channels(&self, api_url: &str, token: &str, guild_id: &str) -> Result<Vec<GuildChannel>> {
        let base = require_api_base(api_url)?;
        let res = self
            .http
            .get(format!("{base}/guilds/{guild_id}/channels"))
            .header("Authorization", token)
            .send()
            .await
            .context("falha ao listar canais")?;
        if !res.status().is_success() {
            bail!("erro ao listar canais (HTTP {})", res.status());
        }
        let raw: Vec<SpacebarGuildChannel> = res.json().await?;
        let list = raw
            .into_iter()
            .filter_map(|c| {
                let kind = channel_kind(c.kind)?;
                Some(GuildChannel {
                    members: if kind == "voice" { self.voice_members(&c.id) } else { Vec::new() },
                    guild_id: c.guild_id.unwrap_or_else(|| guild_id.to_string()),
                    name: c.name.unwrap_or_default(),
                    kind: kind.to_string(),
                    parent_id: c.parent_id,
                    position: c.position,
                    id: c.id,
                })
            })
            .collect();
        Ok(order_channels(list))
    }

    /// People in a voice room, with names from the friends list.
    pub fn voice_members(&self, channel_id: &str) -> Vec<VoiceMember> {
        let rooms = self.voice_rooms.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let friends = self.friends_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let me = self.current_user.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let names = self.user_names.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        rooms
            .get(channel_id)
            .map(|members| members.iter().map(|m| room_member_view(m, &friends, me.as_ref(), &names)).collect())
            .unwrap_or_default()
    }

    /// Every occupied room (channel id → members), for live updates.
    pub fn voice_rooms_snapshot(&self) -> HashMap<String, Vec<VoiceMember>> {
        let ids: Vec<String> = self.voice_rooms.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keys().cloned().collect();
        ids.into_iter().map(|id| { let m = self.voice_members(&id); (id, m) }).collect()
    }

    pub fn voice_state(&self) -> VoiceCallState {
        self.voice_state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// Broadcasts `OP 3 Presence Update` over Spacebar Gateway (`Playing <game>` or `Listening to <track>`).
    pub fn update_presence(
        &self,
        status: &str,
        activity_name: Option<&str>,
        activity_type: u8,
    ) {
        self.send_gateway_command(GatewayCommand::UpdatePresence {
            status: status.to_string(),
            activity_name: activity_name.map(|s| s.to_string()),
            activity_type,
        });
    }

    pub fn send_gateway_command(&self, cmd: GatewayCommand) {
        if let Some(tx) = self.gateway_tx.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref() {
            let _ = tx.send(cmd);
        }
    }

    pub fn stop_gateway(&self) {
        if let Some(tx) = self.gateway_tx.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take() {
            let _ = tx.send(GatewayCommand::Shutdown);
        }
        self.gateway_connected.store(false, Ordering::Relaxed);
    }

    /// Spawns the real Spacebar Gateway WebSocket background task (`OP 10 Hello` -> Heartbeat +
    /// `OP 2 Identify` / `OP 6 Resume` + `OP 3 Presence` + `MESSAGE_CREATE`/`PRESENCE_UPDATE` -> Tauri events).
    pub fn start_gateway(
        &self,
        token: String,
        gateway_url: String,
        api_url: String,
        app: Option<tauri::AppHandle>,
        db: Arc<Database>,
        notif_hub: Arc<NotificationHub>,
    ) {
        self.stop_gateway();

        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<GatewayCommand>();
        *self.gateway_tx.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(cmd_tx);

        let connected_flag = self.gateway_connected.clone();
        let current_user_ref = self.current_user.clone();
        let friends_cache = self.friends_cache.clone();
        let voice_state_ref = self.voice_state.clone();
        let active_voice_ch_ref = self.active_voice_channel_id.clone();
        let voice_rooms_ref = self.voice_rooms.clone();
        let guild_cache_ref = self.guild_cache.clone();
        let friends_for_rooms = self.friends_cache.clone();
        let me_for_rooms = self.current_user.clone();
        let names_ref = self.user_names.clone();
        let names_http = self.http.clone();
        let names_token = token.clone();
        let names_pending: Arc<Mutex<std::collections::HashSet<String>>> = Arc::default();

        // Tauri's runtime, not `tokio::spawn`: this runs from the app's setup on
        // the main thread, where there is no Tokio context, and the launcher
        // panicked at startup whenever a Friendo Voice login was saved.
        tauri::async_runtime::spawn(async move {
            let mut session_id: Option<String> = None;
            let mut gateway_owner = String::new();
            let mut resume_url: Option<String> = None;
            let seq = Arc::new(AtomicI64::new(-1));
            let mut backoff_secs = 1u64;
            let mut ever_ready = false;
            let mut invalid_before_ready_count = 0u32;

            let default_gw = if gateway_url.trim().is_empty() {
                DEFAULT_SPACEBAR_GATEWAY.to_string()
            } else {
                gateway_url
            };
            let api_base = normalize_api_base(&api_url);
            if default_gw.trim().is_empty() || api_base.trim().is_empty() {
                return;
            }

            // Looks up the names of room members who are not friends, then sends the
            // rooms again: the Friendo Voice server only sends user ids in voice states.
            let resolve_room_names = || {
                let missing = {
                    let rooms = voice_rooms_ref.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    let friends = friends_for_rooms.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    let me = me_for_rooms.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
                    let names = names_ref.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    let mut pending = names_pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    let ids: Vec<String> = unnamed_room_users(&rooms, &friends, me.as_ref(), &names)
                        .into_iter()
                        .filter(|id| pending.insert(id.clone()))
                        .collect();
                    ids
                };
                if missing.is_empty() {
                    return;
                }
                let (http, token, base) = (names_http.clone(), names_token.clone(), api_base.clone());
                let (names, pending, rooms_ref) = (names_ref.clone(), names_pending.clone(), voice_rooms_ref.clone());
                let (friends_ref, me_ref, handle) = (friends_for_rooms.clone(), me_for_rooms.clone(), app.clone());
                tauri::async_runtime::spawn(async move {
                    let mut found = false;
                    for id in &missing {
                        if let Some(n) = fetch_user_name(&http, &base, &token, id).await {
                            names.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(id.clone(), n);
                            found = true;
                        }
                        // Not found: try again on the next voice update.
                        pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(id);
                    }
                    if found {
                        let payload = {
                            let rooms = rooms_ref.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                            let friends = friends_ref.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                            let me = me_ref.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
                            rooms_view(&rooms, &friends, me.as_ref(), &names.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
                        };
                        if let Some(h) = handle.as_ref() {
                            let _ = h.emit("social-voice-rooms", &payload);
                        }
                    }
                });
            };

            loop {
                let target_url = build_gateway_url(
                    &default_gw,
                    resume_url.as_deref(),
                    session_id.as_deref(),
                );
                let ws_cfg = WebSocketConfig::default()
                    .max_message_size(Some(128 * 1024 * 1024))
                    .max_frame_size(Some(64 * 1024 * 1024));

                let req = match build_ws_request(&target_url) {
                    Ok(r) => r,
                    Err(_) => return,
                };

                let conn = tokio::time::timeout(
                    Duration::from_secs(CONNECT_TIMEOUT_SECS),
                    connect_async_with_config(req, Some(ws_cfg), false),
                )
                .await;

                let ws_stream = match conn {
                    Ok(Ok((stream, _))) => {
                        backoff_secs = 1;
                        stream
                    }
                    _ => {
                        connected_flag.store(false, Ordering::Relaxed);
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {}
                            cmd = cmd_rx.recv() => {
                                if matches!(cmd, None | Some(GatewayCommand::Shutdown)) {
                                    return;
                                }
                            }
                        }
                        backoff_secs = (backoff_secs * 2).min(20);
                        continue;
                    }
                };

                let (mut write, mut read) = ws_stream.split();
                let (out_tx, mut out_rx) = mpsc::unbounded_channel::<WsMsg>();
                let alive = Arc::new(AtomicBool::new(true));

                let writer_alive = alive.clone();
                let writer_task = tokio::spawn(async move {
                    while let Some(msg) = out_rx.recv().await {
                        if write.send(msg).await.is_err() {
                            break;
                        }
                    }
                    writer_alive.store(false, Ordering::Relaxed);
                });

                let mut hb_task: Option<tokio::task::JoinHandle<()>> = None;
                let mut should_invalidate_resume = false;
                let mut should_terminate_auth = false;
                let mut awaiting_ready = true;
                let mut ready_deadline =
                    tokio::time::Instant::now() + Duration::from_secs(READY_TIMEOUT_SECS);

                loop {
                    tokio::select! {
                        _ = tokio::time::sleep_until(ready_deadline), if awaiting_ready => {
                            break;
                        }
                        frame = read.next() => {
                            let ws_msg = match frame {
                                Some(Ok(m)) => m,
                                _ => break,
                            };
                            let text = match ws_msg {
                                WsMsg::Text(t) => t.to_string(),
                                WsMsg::Binary(b) => match String::from_utf8(b.to_vec()) {
                                    Ok(s) => s,
                                    Err(_) => continue,
                                },
                                WsMsg::Ping(p) => {
                                    let _ = out_tx.send(WsMsg::Pong(p));
                                    continue;
                                }
                                WsMsg::Close(cf) => {
                                    let (code, reason) = match cf {
                                        Some(c) => (u16::from(c.code), c.reason.to_string()),
                                        None => (0, String::new()),
                                    };
                                    if !ever_ready && is_auth_close(code, &reason) {
                                        should_terminate_auth = true;
                                    }
                                    break;
                                }
                                _ => continue,
                            };

                            let Ok(pkt) = serde_json::from_str::<RawGatewayPacket>(&text) else {
                                continue;
                            };
                            if let Some(s) = pkt.s {
                                seq.store(s, Ordering::Relaxed);
                            }

                            match pkt.op {
                                10 => {
                                    let interval_ms = pkt
                                        .d
                                        .get("heartbeat_interval")
                                        .and_then(|v| v.as_u64())
                                        .unwrap_or(40_000)
                                        // 0 would panic the ticker; a flood would hammer the server.
                                        .clamp(1_000, 120_000);
                                    if let Some(h) = hb_task.take() {
                                        h.abort();
                                    }
                                    let hb_tx = out_tx.clone();
                                    let hb_seq = seq.clone();
                                    let hb_alive = alive.clone();
                                    hb_task = Some(tokio::spawn(async move {
                                        let mut ticker = tokio::time::interval(
                                            Duration::from_millis(interval_ms),
                                        );
                                        ticker.tick().await;
                                        loop {
                                            ticker.tick().await;
                                            if !hb_alive.load(Ordering::Relaxed) {
                                                break;
                                            }
                                            let s = hb_seq.load(Ordering::Relaxed);
                                            let d = if s >= 0 {
                                                serde_json::json!(s)
                                            } else {
                                                serde_json::Value::Null
                                            };
                                            let hb = serde_json::json!({"op": 1, "d": d}).to_string();
                                            if hb_tx.send(WsMsg::Text(hb.into())).is_err() {
                                                break;
                                            }
                                        }
                                    }));

                                    let ident = if let Some(sid) = session_id.as_deref() {
                                        let s = seq.load(Ordering::Relaxed);
                                        serde_json::json!({
                                            "op": 6,
                                            "d": {
                                                "token": token,
                                                "session_id": sid,
                                                "seq": if s >= 0 { s } else { 0 }
                                            }
                                        })
                                    } else {
                                        serde_json::json!({
                                            "op": 2,
                                            "d": {
                                                "token": token,
                                                "capabilities": 16381,
                                                "compress": false,
                                                "large_threshold": 1000,
                                                "properties": {
                                                    "os": "Windows",
                                                    "browser": "FriendoLauncher",
                                                    "device": "FriendoLauncher",
                                                    "client_build_number": 0,
                                                    "release_channel": "Stable",
                                                    "browser_user_agent": GATEWAY_USER_AGENT
                                                },
                                                "presence": {
                                                    "status": "online",
                                                    "since": null,
                                                    "activities": [],
                                                    "afk": false
                                                }
                                            }
                                        })
                                    };
                                    let _ = out_tx.send(WsMsg::Text(ident.to_string().into()));
                                    ready_deadline = tokio::time::Instant::now()
                                        + Duration::from_secs(READY_TIMEOUT_SECS);
                                    awaiting_ready = true;
                                }
                                1 => {
                                    let s = seq.load(Ordering::Relaxed);
                                    let d = if s >= 0 {
                                        serde_json::json!(s)
                                    } else {
                                        serde_json::Value::Null
                                    };
                                    let hb = serde_json::json!({"op": 1, "d": d}).to_string();
                                    let _ = out_tx.send(WsMsg::Text(hb.into()));
                                }
                                7 => break,
                                9 => {
                                    should_invalidate_resume = true;
                                    if !ever_ready {
                                        invalid_before_ready_count += 1;
                                        if invalid_before_ready_count >= 2 {
                                            should_terminate_auth = true;
                                        }
                                    }
                                    break;
                                }
                                0 => {
                                    let ev_name = pkt.t.as_deref().unwrap_or("");
                                    match ev_name {
                                        "READY" => {
                                            awaiting_ready = false;
                                            if let Ok(ready) = serde_json::from_value::<SpacebarReadyPayload>(pkt.d) {
                                                ever_ready = true;
                                                invalid_before_ready_count = 0;
                                                connected_flag.store(true, Ordering::Relaxed);
                                                session_id = if ready.session_id.is_empty() {
                                                    None
                                                } else {
                                                    Some(ready.session_id.clone())
                                                };
                                                resume_url = ready.resume_gateway_url.clone();
                                                gateway_owner.clone_from(&ready.user.id);
                                                *current_user_ref.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(ready.user.clone());

                                                // Servers and who is in each voice room.
                                                {
                                                    let mut rooms = voice_rooms_ref.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                                                    rooms.clear();
                                                    for g in &ready.guilds {
                                                        for vs in &g.voice_states {
                                                            apply_voice_state(&mut rooms, vs, &api_base);
                                                        }
                                                    }
                                                    *guild_cache_ref.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = ready
                                                        .guilds
                                                        .iter()
                                                        .map(|g| GuildSummary {
                                                            id: g.id.clone(),
                                                            name: g.name.clone(),
                                                            icon_url: guild_icon_url(&api_base, &g.id, g.icon.as_deref()),
                                                        })
                                                        .collect();
                                                }
                                                resolve_room_names();

                                                // Populate friend map from relationships + private channels + presences
                                                let mut dm_by_user: HashMap<String, String> = HashMap::new();
                                                for ch in &ready.private_channels {
                                                    if ch.kind == 1 {
                                                        if let Some(rec) = ch.recipients.first() {
                                                            dm_by_user.insert(rec.id.clone(), ch.id.clone());
                                                        } else if let Some(rid) = ch.recipient_ids.first() {
                                                            dm_by_user.insert(rid.clone(), ch.id.clone());
                                                        }
                                                    }
                                                }
                                                let mut presence_by_user: HashMap<String, SpacebarPresencePayload> = HashMap::new();
                                                for p in ready.presences {
                                                    if let Some(u) = p.user.as_ref() {
                                                        presence_by_user.insert(u.id.clone(), p);
                                                    }
                                                }

                                                let mut cache = friends_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                                                for rel in ready.relationships {
                                                    if rel.kind != 1 {
                                                        continue;
                                                    }
                                                    if let Some(u) = rel.user {
                                                        let (pres, act, playing, listening) = presence_by_user
                                                            .get(&u.id)
                                                            .map(parse_presence_summary)
                                                            .unwrap_or_else(|| ("offline".into(), None, None, None));
                                                        let entry = FriendEntry {
                                                            id: u.id.clone(),
                                                            username: u.username.clone(),
                                                            display_name: u.display_name(),
                                                            avatar_url: u.avatar_url(&api_base),
                                                            presence: pres,
                                                            activity_text: act,
                                                            playing_game_title: playing,
                                                            listening_track: listening,
                                                            chirper_id: chirper::assign_for_user(&u.id).to_string(),
                                                            pinned: false,
                                                            channel_id: dm_by_user.get(&u.id).cloned(),
                                                            in_voice_channel: None,
                                                            netplay_room_code: None,
                                                        };
                                                        cache.insert(u.id.clone(), entry);
                                                    }
                                                }
                                                let snapshot: Vec<FriendEntry> = cache.values().cloned().collect();
                                                drop(cache);
                                                let _ = db.set_kv("cached_friends", &snapshot);
                                            }
                                        }
                                        "RESUMED" => {
                                            awaiting_ready = false;
                                            ever_ready = true;
                                            connected_flag.store(true, Ordering::Relaxed);
                                        }
                                        "CHANNEL_CREATE" => {
                                            if let Ok(channel) = serde_json::from_value::<SpacebarChannel>(pkt.d) {
                                                let active = current_user_ref.lock().ok()
                                                    .and_then(|user| user.as_ref().map(|u| u.id.clone()));
                                                let binding = friends_cache.lock().ok().and_then(|mut friends| {
                                                    bind_first_dm(&channel, &gateway_owner, active.as_deref(), &mut friends)
                                                });
                                                if let (Some(handle), Some(dm)) = (app.as_ref(), binding) {
                                                    let _ = handle.emit("social-dm", &dm);
                                                }
                                            }
                                        }
                                        "MESSAGE_CREATE" => {
                                            if let Ok(raw_msg) = serde_json::from_value::<SpacebarMessage>(pkt.d) {
                                                let dm = spacebar_msg_to_dm(raw_msg, &api_base);
                                                let _ = db.save_chat_message(&dm);

                                                if let Some(handle) = app.as_ref() {
                                                    let _ = handle.emit("social-message", &dm);
                                                }

                                                let is_self = current_user_ref
                                                    .lock()
                                                    .unwrap()
                                                    .as_ref()
                                                    .map(|u| u.id == dm.author_id)
                                                    .unwrap_or(false);
                                                if !is_self {
                                                    let settings = db.get_settings();
                                                    let kind = if dm.netplay_room_code.is_some() {
                                                        "netplay_invite"
                                                    } else {
                                                        "message"
                                                    };
                                                    let body = if dm.netplay_room_code.is_some() {
                                                        // The full invitation belongs in the chat, not notification previews.
                                                        "Você recebeu um convite para jogar no Friendo Play.".to_string()
                                                    } else if dm.sketch_data_url.is_some() && dm.content.is_empty() {
                                                        "Enviou um desenho no Pictoverse".to_string()
                                                    } else {
                                                        dm.content.clone()
                                                    };
                                                    let notif = DashNotification {
                                                        id: format!("dm:{}", dm.id),
                                                        kind: kind.into(),
                                                        title: dm.author_name.clone(),
                                                        body,
                                                        source_app: Some("Friendo Voice".into()),
                                                        chirper_id: Some(
                                                            chirper::assign_for_user(&dm.author_id).to_string(),
                                                        ),
                                                        icon_url: dm.author_avatar.clone(),
                                                        timestamp: dm.timestamp,
                                                        read: false,
                                                    };
                                                    let _ = notif_hub.publish(
                                                        &db,
                                                        app.as_ref(),
                                                        notif,
                                                        settings.do_not_disturb,
                                                        settings.notifications_enabled,
                                                    );
                                                }
                                            }
                                        }
                                        "PRESENCE_UPDATE" => {
                                            if let Ok(pres_pkt) = serde_json::from_value::<SpacebarPresencePayload>(pkt.d) {
                                                // Presence of the user (other sessions, the Friendo Voice app) and of
                                                // server members who are not friends is not friend news: skipping it
                                                // stops self-notifications ("user came online") about oneself.
                                                let is_friend_update = pres_pkt.user.as_ref().is_some_and(|u| {
                                                    let is_self = current_user_ref
                                                        .lock()
                                                        .unwrap()
                                                        .as_ref()
                                                        .is_some_and(|me| me.id == u.id);
                                                    !is_self && friends_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains_key(&u.id)
                                                });
                                                if let Some(u) = pres_pkt.user.as_ref().filter(|_| is_friend_update) {
                                                    let (status, act_text, playing, listening) =
                                                        parse_presence_summary(&pres_pkt);
                                                    let mut notify_info: Option<(String, String, String, String, Option<String>)> = None;

                                                    let updated_entry = {
                                                        let mut cache = friends_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                                                        let prev_status = cache
                                                            .get(&u.id)
                                                            .map(|f| f.presence.clone())
                                                            .unwrap_or_else(|| "offline".into());
                                                        let prev_game = cache
                                                            .get(&u.id)
                                                            .and_then(|f| f.playing_game_title.clone());

                                                        let entry = cache
                                                            .entry(u.id.clone())
                                                            .or_insert_with(|| FriendEntry {
                                                                id: u.id.clone(),
                                                                username: u.username.clone(),
                                                                display_name: u.display_name(),
                                                                avatar_url: u.avatar_url(&api_base),
                                                                presence: status.clone(),
                                                                activity_text: act_text.clone(),
                                                                playing_game_title: playing.clone(),
                                                                listening_track: listening.clone(),
                                                                chirper_id: chirper::assign_for_user(&u.id).to_string(),
                                                                pinned: false,
                                                                channel_id: None,
                                                                in_voice_channel: None,
                                                                netplay_room_code: None,
                                                            });

                                                        entry.presence = status.clone();
                                                        entry.activity_text = act_text.clone();
                                                        entry.playing_game_title = playing.clone();
                                                        entry.listening_track = listening.clone();

                                                        if playing.is_some() && playing != prev_game {
                                                            notify_info = Some((
                                                                "friend_playing".into(),
                                                                entry.display_name.clone(),
                                                                format!(
                                                                    "Começou a jogar {}",
                                                                    playing.as_deref().unwrap_or("")
                                                                ),
                                                                entry.chirper_id.clone(),
                                                                entry.avatar_url.clone(),
                                                            ));
                                                        } else if prev_status == "offline" && status == "online" {
                                                            notify_info = Some((
                                                                "friend_online".into(),
                                                                entry.display_name.clone(),
                                                                "Ficou online no Friendo Voice".into(),
                                                                entry.chirper_id.clone(),
                                                                entry.avatar_url.clone(),
                                                            ));
                                                        }

                                                        entry.clone()
                                                    };

                                                    if let Some(handle) = app.as_ref() {
                                                        let _ = handle.emit("social-presence", &updated_entry);
                                                    }

                                                    if let Some((kind, title, body, cid, avatar)) = notify_info {
                                                        let settings = db.get_settings();
                                                        let allow_kind = (kind == "friend_online"
                                                            && settings.friend_online_notifications)
                                                            || (kind == "friend_playing"
                                                                && settings.friend_playing_notifications);
                                                        if allow_kind {
                                                            let notif = DashNotification {
                                                                id: format!("pres:{}:{}", u.id, chrono::Utc::now().timestamp_millis()),
                                                                kind,
                                                                title,
                                                                body,
                                                                source_app: Some("Friendo Voice".into()),
                                                                chirper_id: Some(cid),
                                                                icon_url: avatar,
                                                                timestamp: chrono::Utc::now().timestamp_millis(),
                                                                read: false,
                                                            };
                                                            let _ = notif_hub.publish(
                                                                &db,
                                                                app.as_ref(),
                                                                notif,
                                                                settings.do_not_disturb,
                                                                settings.notifications_enabled,
                                                            );
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        "READY_SUPPLEMENTAL" => {
                                            // Who was already in each voice room when we connected.
                                            if let Ok(sup) = serde_json::from_value::<SpacebarReadySupplemental>(pkt.d) {
                                                let rooms_payload: HashMap<String, Vec<VoiceMember>> = {
                                                    let mut rooms = voice_rooms_ref.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                                                    for g in &sup.guilds {
                                                        for vs in &g.voice_states {
                                                            apply_voice_state(&mut rooms, vs, &api_base);
                                                        }
                                                    }
                                                    let friends = friends_for_rooms.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                                                    let me = me_for_rooms.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
                                                    rooms_view(&rooms, &friends, me.as_ref(), &names_ref.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
                                                };
                                                resolve_room_names();
                                                if let Some(handle) = app.as_ref() {
                                                    let _ = handle.emit("social-voice-rooms", &rooms_payload);
                                                }
                                            }
                                        }
                                        "VOICE_STATE_UPDATE" => {
                                            if let Ok(vs_evt) = serde_json::from_value::<SpacebarVoiceState>(pkt.d) {
                                                // Rooms of every server (the Friendo Voice screen shows them all).
                                                let rooms_payload: HashMap<String, Vec<VoiceMember>> = {
                                                    let mut rooms = voice_rooms_ref.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                                                    apply_voice_state(&mut rooms, &vs_evt, &api_base);
                                                    let friends = friends_for_rooms.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                                                    let me = me_for_rooms.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
                                                    rooms_view(&rooms, &friends, me.as_ref(), &names_ref.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
                                                };
                                                resolve_room_names();
                                                if let Some(handle) = app.as_ref() {
                                                    let _ = handle.emit("social-voice-rooms", &rooms_payload);
                                                }
                                                let active_ch = active_voice_ch_ref.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
                                                if let Some(ch_id) = active_ch {
                                                    let updated = {
                                                        let mut state = voice_state_ref.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                                                        if vs_evt.channel_id.as_deref() == Some(ch_id.as_str()) {
                                                            let friend_name = friends_cache
                                                                .lock()
                                                                .unwrap()
                                                                .get(&vs_evt.user_id)
                                                                .map(|f| f.display_name.clone())
                                                                .or_else(|| {
                                                                    vs_evt.member.as_ref().and_then(|mb| {
                                                                        mb.nick.clone().filter(|n| !n.trim().is_empty())
                                                                            .or_else(|| mb.user.as_ref().map(|u| u.display_name()))
                                                                    })
                                                                })
                                                                .or_else(|| names_ref.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&vs_evt.user_id).map(|n| n.name.clone()))
                                                                .unwrap_or_else(|| "Alguém".to_string());
                                                            if let Some(p) = state
                                                                .participants
                                                                .iter_mut()
                                                                .find(|p| p.id == vs_evt.user_id)
                                                            {
                                                                p.muted = vs_evt.self_mute || vs_evt.self_deaf;
                                                            } else {
                                                                state.participants.push(VoiceParticipant {
                                                                    id: vs_evt.user_id.clone(),
                                                                    name: friend_name,
                                                                    speaking: false,
                                                                    muted: vs_evt.self_mute || vs_evt.self_deaf,
                                                                });
                                                            }
                                                        } else {
                                                            state.participants.retain(|p| p.id != vs_evt.user_id);
                                                        }
                                                        state.clone()
                                                    };
                                                    if let Some(handle) = app.as_ref() {
                                                        let _ = handle.emit("social-voice-state", &updated);
                                                    }
                                                }
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                                _ => {}
                            }
                        }
                        cmd = cmd_rx.recv() => {
                            match cmd {
                                None | Some(GatewayCommand::Shutdown) => {
                                    alive.store(false, Ordering::Relaxed);
                                    if let Some(h) = hb_task.take() {
                                        h.abort();
                                    }
                                    writer_task.abort();
                                    connected_flag.store(false, Ordering::Relaxed);
                                    return;
                                }
                                Some(GatewayCommand::UpdatePresence { status, activity_name, activity_type }) => {
                                    let activities = match activity_name.filter(|s| !s.trim().is_empty()) {
                                        Some(name) => serde_json::json!([{
                                            "name": name,
                                            "type": activity_type
                                        }]),
                                        None => serde_json::json!([]),
                                    };
                                    let pkt = serde_json::json!({
                                        "op": 3,
                                        "d": {
                                            "since": null,
                                            "activities": activities,
                                            "status": status,
                                            "afk": status == "idle"
                                        }
                                    });
                                    let _ = out_tx.send(WsMsg::Text(pkt.to_string().into()));
                                }
                                Some(GatewayCommand::VoiceState { guild_id, channel_id, self_mute, self_deaf, self_video }) => {
                                    let pkt = serde_json::json!({
                                        "op": 4,
                                        "d": {
                                            "guild_id": guild_id,
                                            "channel_id": channel_id,
                                            "self_mute": self_mute || self_deaf,
                                            "self_deaf": self_deaf,
                                            "self_video": self_video,
                                            "flags": 3
                                        }
                                    });
                                    let _ = out_tx.send(WsMsg::Text(pkt.to_string().into()));
                                }
                            }
                        }
                    }
                }

                alive.store(false, Ordering::Relaxed);
                connected_flag.store(false, Ordering::Relaxed);
                if let Some(h) = hb_task.take() {
                    h.abort();
                }
                writer_task.abort();
                if should_terminate_auth {
                    return;
                }
                if should_invalidate_resume {
                    gateway_owner.clear();
                    session_id = None;
                    resume_url = None;
                    seq.store(-1, Ordering::Relaxed);
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
    }

    /// Refreshes friends from Spacebar REST (when logged in) and merges with SQLite offline cache.
    pub async fn sync_friends(
        &self,
        db: &Database,
        vault: &SecretVault,
        settings: &ShellSettings,
    ) -> Vec<FriendEntry> {
        let base = normalize_api_base(&settings.friendo_voice_api_url);
        let mut pinned_ids: HashMap<String, bool> = db
            .get_kv::<Vec<FriendEntry>>("cached_friends")
            .ok()
            .flatten()
            .unwrap_or_default()
            .into_iter()
            .map(|f| (f.id, f.pinned))
            .collect();

        if let Some(token) = self.load_token(vault).filter(|_| !base.is_empty()) {
            if let Ok(rels) = self.get_relationships(&base, &token).await {
                let dms = self.get_dm_channels(&base, &token).await.unwrap_or_default();
                let mut dm_map: HashMap<String, String> = HashMap::new();
                for ch in dms {
                    if ch.kind == 1 {
                        if let Some(rec) = ch.recipients.first() {
                            dm_map.insert(rec.id.clone(), ch.id.clone());
                        } else if let Some(rid) = ch.recipient_ids.first() {
                            dm_map.insert(rid.clone(), ch.id.clone());
                        }
                    }
                }

                let mut cache = self.friends_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                for rel in rels {
                    if rel.kind != 1 {
                        continue;
                    }
                    if let Some(u) = rel.user {
                        let pinned = pinned_ids.remove(&u.id).unwrap_or(false);
                        let existing_presence = cache.get(&u.id).cloned();
                        let entry = FriendEntry {
                            id: u.id.clone(),
                            username: u.username.clone(),
                            display_name: u.display_name(),
                            avatar_url: u.avatar_url(&base),
                            presence: existing_presence
                                .as_ref()
                                .map(|e| e.presence.clone())
                                .unwrap_or_else(|| "offline".into()),
                            activity_text: existing_presence
                                .as_ref()
                                .and_then(|e| e.activity_text.clone()),
                            playing_game_title: existing_presence
                                .as_ref()
                                .and_then(|e| e.playing_game_title.clone()),
                            listening_track: existing_presence
                                .as_ref()
                                .and_then(|e| e.listening_track.clone()),
                            chirper_id: existing_presence
                                .as_ref()
                                .map(|e| e.chirper_id.clone())
                                .unwrap_or_else(|| chirper::assign_for_user(&u.id).to_string()),
                            pinned,
                            channel_id: dm_map
                                .get(&u.id)
                                .cloned()
                                .or_else(|| existing_presence.and_then(|e| e.channel_id)),
                            in_voice_channel: None,
                            netplay_room_code: None,
                        };
                        cache.insert(u.id, entry);
                    }
                }
                let mut out: Vec<FriendEntry> = cache.values().cloned().collect();
                sort_friends(&mut out);
                let _ = db.set_kv("cached_friends", &out);
                return out;
            }
        }

        // Offline fallback: in-memory cache or SQLite cache
        let mem: Vec<FriendEntry> = self.friends_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).values().cloned().collect();
        if !mem.is_empty() {
            let mut out = mem;
            sort_friends(&mut out);
            return out;
        }
        let mut cached = db
            .get_kv::<Vec<FriendEntry>>("cached_friends")
            .ok()
            .flatten()
            .unwrap_or_default();
        sort_friends(&mut cached);
        cached
    }

    /// Loads chat messages from Spacebar REST when online, caching them to SQLite,
    /// or directly from SQLite when offline.
    pub async fn load_messages(
        &self,
        db: &Database,
        vault: &SecretVault,
        settings: &ShellSettings,
        channel_id: &str,
        limit: u32,
    ) -> Vec<DirectMessage> {
        if let Some(token) = self.load_token(vault) {
            if let Ok(msgs) = self
                .get_channel_messages(&settings.friendo_voice_api_url, &token, channel_id, limit)
                .await
            {
                for m in &msgs {
                    let _ = db.save_chat_message(m);
                }
                return msgs;
            }
        }
        db.list_chat_messages(channel_id, limit as usize)
            .unwrap_or_default()
    }

    /// Builds a complete `SocialProfile` combining Friendo Voice account info (when online)
    /// with local SQLite library/achievement/playtime statistics (always works offline!).
    pub fn build_profile(
        &self,
        db: &Database,
        settings: &ShellSettings,
        discord_rpc_connected: bool,
        current_activity: Option<String>,
    ) -> SocialProfile {
        let games = db.list_games().unwrap_or_default();
        let achievements = db.list_achievements(None).unwrap_or_default();

        let games_count = games.iter().filter(|g| !g.hidden).count() as u32;
        let mastered_count = games.iter().filter(|g| g.mastered_hardcore).count() as u32;
        let unlocked_achs: Vec<_> = achievements.iter().filter(|a| a.unlocked).collect();
        let achievements_count = unlocked_achs.len() as u32;
        let points: u32 = unlocked_achs.iter().map(|a| a.points).sum();

        let fav_game = settings
            .profile_favorite_game_id
            .as_deref()
            .and_then(|fid| games.iter().find(|g| g.id == fid))
            .or_else(|| games.iter().max_by_key(|g| g.play_time_ms));

        let friends_count = {
            let mem = self.friends_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).len();
            if mem > 0 {
                mem as u32
            } else {
                db.get_kv::<Vec<FriendEntry>>("cached_friends")
                    .ok()
                    .flatten()
                    .map(|v| v.len() as u32)
                    .unwrap_or(0)
            }
        };

        let remote_user = self.current_user.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let connected_fv = self.is_connected();

        SocialProfile {
            user_id: remote_user
                .as_ref()
                .map(|u| u.id.clone())
                .unwrap_or_else(|| "local_profile".into()),
            display_name: remote_user
                .as_ref()
                .map(SpacebarUser::display_name)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| settings.profile_display_name.clone()),
            username: remote_user
                .as_ref()
                .map(|u| u.username.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| settings.profile_display_name.to_lowercase().replace(' ', "")),
            avatar_url: remote_user
                .as_ref()
                .and_then(|u| u.avatar_url(&settings.friendo_voice_api_url))
                .or_else(|| settings.profile_avatar_path.clone()),
            custom_status: settings.profile_custom_status.clone(),
            presence: settings.presence_mode.clone(),
            chirper_id: settings.profile_chirper_id.clone(),
            points,
            favorite_game_id: fav_game.map(|g| g.id.clone()),
            favorite_game_title: fav_game.map(|g| g.title.clone()),
            favorite_game_hours: fav_game
                .map(|g| (g.play_time_ms as f32) / 3_600_000.0)
                .unwrap_or(0.0),
            friends_count,
            games_count,
            achievements_count,
            mastered_count,
            connected_friendo_voice: connected_fv,
            connected_discord_rpc: discord_rpc_connected,
            connected_ra: settings.ra_enabled && !settings.ra_username.trim().is_empty(),
            current_activity,
        }
    }
}

/// Session imported locally (read-only) from an installed Friendo Voice desktop app.
/// Never derives `Debug` with the raw token to avoid accidental secret logging.
#[derive(Clone)]
pub struct ImportedFriendoSession {
    pub token: String,
    pub email: Option<String>,
    pub api_url: String,
    pub gateway_url: String,
    pub media_url: String,
}

impl std::fmt::Debug for ImportedFriendoSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportedFriendoSession")
            .field("token", &"<redacted>")
            .field("email", &self.email)
            .field("api_url", &self.api_url)
            .finish()
    }
}

fn friendo_voice_leveldb_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs_out = Vec::new();
    if let Some(local) = dirs::data_local_dir() {
        dirs_out.push(
            local
                .join("Friendo Voice")
                .join("WebView2")
                .join("EBWebView")
                .join("Default")
                .join("Local Storage")
                .join("leveldb"),
        );
    }
    if let Some(roaming) = dirs::config_dir() {
        dirs_out.push(
            roaming
                .join("Friendo Voice")
                .join("Local Storage")
                .join("leveldb"),
        );
    }
    dirs_out
}

/// True when the Friendo Voice desktop application (2.0 WebView2 or 1.x) is installed on this PC.
pub fn detect_installed_app() -> bool {
    if let Some(local) = dirs::data_local_dir() {
        if local
            .join("Programs")
            .join("Friendo Voice")
            .join("Friendo Voice.exe")
            .is_file()
        {
            return true;
        }
    }
    friendo_voice_leveldb_dirs().into_iter().any(|d| d.is_dir())
}

fn read_file_shared(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        const FILE_SHARE_WRITE: u32 = 2;
        const FILE_SHARE_DELETE: u32 = 4;
        let mut f = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .open(path)?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        Ok(buf)
    }
    #[cfg(not(windows))]
    {
        std::fs::read(path)
    }
}

fn read_varint(data: &[u8], pos: &mut usize) -> Option<u64> {
    let mut result = 0u64;
    let mut shift = 0u32;
    while *pos < data.len() && shift < 64 {
        let b = data[*pos];
        *pos += 1;
        result |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 {
            return Some(result);
        }
        shift += 7;
    }
    None
}

fn decode_leveldb_block(file: &[u8], offset: u64, size: u64) -> Option<Vec<u8>> {
    let start = usize::try_from(offset).ok()?;
    let len = usize::try_from(size).ok()?;
    let end = start.checked_add(len)?;
    let trailer = end.checked_add(1)?;
    if trailer > file.len() || len > 16 * 1024 * 1024 {
        return None;
    }
    let raw = &file[start..end];
    match file[end] {
        0 => Some(raw.to_vec()),
        1 => snap::raw::Decoder::new().decompress_vec(raw).ok(),
        _ => None,
    }
}

/// Extracts uncompressed + Snappy-decompressed payloads from a LevelDB `.ldb` SSTable or `.log` file.
fn collect_leveldb_payload_chunks(bytes: &[u8], is_ldb: bool) -> Vec<Vec<u8>> {
    let mut chunks = Vec::new();
    const LDB_MAGIC: [u8; 8] = [0x57, 0xfb, 0x80, 0x8b, 0x24, 0x75, 0x47, 0xdb];
    if is_ldb && bytes.len() >= 48 && bytes[bytes.len() - 8..] == LDB_MAGIC {
        let footer = &bytes[bytes.len() - 48..bytes.len() - 8];
        let mut p = 0usize;
        // Skip metaindex_handle (offset, size), then read index_handle (offset, size)
        if read_varint(footer, &mut p).is_some() && read_varint(footer, &mut p).is_some() {
            if let (Some(idx_off), Some(idx_sz)) = (read_varint(footer, &mut p), read_varint(footer, &mut p)) {
                if let Some(index_block) = decode_leveldb_block(bytes, idx_off, idx_sz) {
                    // Index block ends with restart array + num_restarts (u32 LE)
                    if index_block.len() >= 4 {
                        let restarts = u32::from_le_bytes(
                            index_block[index_block.len() - 4..].try_into().unwrap_or([0; 4]),
                        ) as usize;
                        let limit = index_block.len().saturating_sub(4 + restarts.saturating_mul(4));
                        let mut ip = 0usize;
                        while ip < limit {
                            let Some(_shared) = read_varint(&index_block[..limit], &mut ip) else { break };
                            let Some(non_shared) = read_varint(&index_block[..limit], &mut ip) else { break };
                            let Some(val_len) = read_varint(&index_block[..limit], &mut ip) else { break };
                            let key_end = ip.saturating_add(non_shared as usize);
                            let val_end = key_end.saturating_add(val_len as usize);
                            if val_end > limit {
                                break;
                            }
                            let mut vp = key_end;
                            if let (Some(boff), Some(bsz)) = (
                                read_varint(&index_block[..val_end], &mut vp),
                                read_varint(&index_block[..val_end], &mut vp),
                            ) {
                                if let Some(blk) = decode_leveldb_block(bytes, boff, bsz) {
                                    chunks.push(blk);
                                }
                            }
                            ip = val_end;
                        }
                    }
                }
            }
        }
    }
    if chunks.is_empty() {
        // Also strip LevelDB 32 KiB WAL block headers (7 bytes per physical record) if `.log`
        const BLOCK_SIZE: usize = 32768;
        let mut assembled = Vec::with_capacity(bytes.len());
        let mut blk_start = 0usize;
        while blk_start < bytes.len() {
            let blk_end = (blk_start + BLOCK_SIZE).min(bytes.len());
            let mut p = blk_start;
            while p + 7 <= blk_end {
                let len = u16::from_le_bytes([bytes[p + 4], bytes[p + 5]]) as usize;
                let rec_type = bytes[p + 6];
                if rec_type == 0 || p + 7 + len > blk_end {
                    break;
                }
                assembled.extend_from_slice(&bytes[p + 7..p + 7 + len]);
                p += 7 + len;
            }
            blk_start = blk_end;
        }
        if !assembled.is_empty() {
            chunks.push(assembled);
        }
        chunks.push(bytes.to_vec());
    }
    chunks
}

fn find_json_object_end(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if bytes.get(start) != Some(&b'{') {
        return None;
    }
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    for (idx, &b) in bytes[start..].iter().enumerate() {
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
        } else {
            match b {
                b'"' => in_str = true,
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(start + idx + 1);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

fn parse_session_json(json_text: &str) -> Option<ImportedFriendoSession> {
    let val: serde_json::Value = serde_json::from_str(json_text).ok()?;
    // 1. Modern `fv_session` format: `{ "token": "...", "apiBase": "...", "email": "..." }`
    if let Some(tok) = val.get("token").and_then(|v| v.as_str()).map(str::trim).filter(|t| t.len() >= 16) {
        let api = val
            .get("apiBase")
            .or_else(|| val.get("api_url"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| s.starts_with("https://"))
            .unwrap_or(DEFAULT_SPACEBAR_API)
            .to_string();
        let email = val.get("email").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        return Some(ImportedFriendoSession {
            token: tok.to_string(),
            email,
            api_url: api,
            gateway_url: DEFAULT_SPACEBAR_GATEWAY.to_string(),
            media_url: DEFAULT_FRIENDO_VOZ_BASE.to_string(),
        });
    }
    // 2. Legacy `userinfos` format: `{ "currentuser": "<id>", "users": { "<id>": { "token": "...", "email": "..." } } }`
    let users = val.get("users")?.as_object()?;
    let preferred_id = val.get("currentuser").and_then(|v| v.as_str());
    let entry = preferred_id
        .and_then(|id| users.get(id))
        .or_else(|| users.values().find(|u| u.get("token").and_then(|t| t.as_str()).is_some_and(|t| t.len() >= 16)))?;
    let tok = entry.get("token")?.as_str()?.trim();
    if tok.len() < 16 {
        return None;
    }
    let email = entry.get("email").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let api = normalize_api_base(
        entry
            .pointer("/serverurls/api")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| s.starts_with("https://"))
            .unwrap_or(DEFAULT_SPACEBAR_API),
    );
    Some(ImportedFriendoSession {
        token: tok.to_string(),
        email,
        api_url: api,
        gateway_url: DEFAULT_SPACEBAR_GATEWAY.to_string(),
        media_url: DEFAULT_FRIENDO_VOZ_BASE.to_string(),
    })
}

/// Scans a raw LevelDB chunk for `fv_session` or `userinfos` JSON (both UTF-8 and UTF-16LE Chromium encodings).
pub fn extract_session_from_chunk(chunk: &[u8]) -> Option<ImportedFriendoSession> {
    let mut candidates: Vec<ImportedFriendoSession> = Vec::new();
    for key in ["fv_session", "userinfos"] {
        let needle = key.as_bytes();
        let mut search_from = 0usize;
        while let Some(rel) = chunk[search_from..].windows(needle.len()).position(|w| w == needle) {
            let pos = search_from + rel + needle.len();
            search_from = pos;
            // Chromium localStorage value starts shortly after the key (`0x01` + UTF-8 or `0x00` + UTF-16LE)
            let scan_end = (pos + 24).min(chunk.len());
            // Try UTF-8 JSON `{`
            if let Some(b_off) = chunk[pos..scan_end].iter().position(|&b| b == b'{') {
                let start = pos + b_off;
                let window_end = (start + 65536).min(chunk.len());
                let slice = String::from_utf8_lossy(&chunk[start..window_end]);
                if let Some(end) = find_json_object_end(&slice, 0) {
                    if let Some(sess) = parse_session_json(&slice[..end]) {
                        candidates.push(sess);
                        continue;
                    }
                }
            }
            // Try UTF-16LE JSON `{\0`
            if let Some(u_off) = chunk[pos..scan_end].windows(2).position(|w| w == [b'{', 0]) {
                let start = pos + u_off;
                let window_end = (start + 131072).min(chunk.len());
                let raw = &chunk[start..window_end];
                let units: Vec<u16> = raw
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                let decoded = String::from_utf16_lossy(&units);
                if let Some(end) = find_json_object_end(&decoded, 0) {
                    if let Some(sess) = parse_session_json(&decoded[..end]) {
                        candidates.push(sess);
                    }
                }
            }
        }
    }
    // Prefer the last match in the log/block (most recent write)
    candidates.pop()
}

/// Reads the active session (read-only) from the installed Friendo Voice desktop app on this PC.
pub fn extract_installed_app_session() -> Option<ImportedFriendoSession> {
    for dir in friendo_voice_leveldb_dirs() {
        if !dir.is_dir() {
            continue;
        }
        let mut files: Vec<(std::time::SystemTime, bool, std::path::PathBuf)> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                if ext != "log" && ext != "ldb" {
                    continue;
                }
                let mtime = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                files.push((mtime, ext == "ldb", p));
            }
        }
        // Newest files first (`.log` WAL usually has the freshest session)
        files.sort_by(|a, b| b.0.cmp(&a.0));
        for (_mtime, is_ldb, path) in files {
            let Ok(bytes) = read_file_shared(&path) else { continue };
            for chunk in collect_leveldb_payload_chunks(&bytes, is_ldb) {
                if let Some(sess) = extract_session_from_chunk(&chunk) {
                    return Some(sess);
                }
            }
        }
    }
    None
}

fn normalize_api_base(api_url: &str) -> String {
    let trimmed = api_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        DEFAULT_SPACEBAR_API.to_string()
    } else if trimmed.ends_with("/api") {
        format!("{trimmed}/v9")
    } else {
        trimmed.to_string()
    }
}

fn require_api_base(api_url: &str) -> Result<String> {
    let base = normalize_api_base(api_url);
    if base.is_empty() {
        bail!("{}", crate::i18n::msg("err.social.configure_server"));
    }
    Ok(base)
}

fn require_media_base(media_url: &str) -> Result<String> {
    let base = media_url.trim().trim_end_matches('/');
    let resolved = if base.is_empty() {
        DEFAULT_FRIENDO_VOZ_BASE
    } else {
        base
    };
    if resolved.is_empty() {
        bail!("{}", crate::i18n::msg("err.social.configure_media"));
    }
    Ok(resolved.to_string())
}

/// Derives default Spacebar gateway (`wss://<origin>/?encoding=json&v=9`) and media base (`<origin>`)
/// from a Spacebar REST URL (`https://<host>/api/v9`) when the user only specifies the server address.
pub fn derive_endpoints_from_api(api_url: &str) -> (String, String) {
    let origin = api_origin(api_url);
    if origin.is_empty() {
        return (String::new(), String::new());
    }
    let gw = if let Some(rest) = origin.strip_prefix("https://") {
        format!("wss://{rest}/?encoding=json&v=9")
    } else if let Some(rest) = origin.strip_prefix("http://") {
        format!("ws://{rest}/?encoding=json&v=9")
    } else {
        String::new()
    };
    (gw, origin)
}

fn api_origin(api_url: &str) -> String {
    let trimmed = normalize_api_base(api_url);
    if let Some(idx) = trimmed.find("/api/") {
        trimmed[..idx].to_string()
    } else {
        trimmed
    }
}

fn build_ws_request(url: &str) -> std::result::Result<WsRequest, tokio_tungstenite::tungstenite::Error> {
    let mut req = url.into_client_request()?;
    req.headers_mut()
        .insert(USER_AGENT, HeaderValue::from_static(GATEWAY_USER_AGENT));
    Ok(req)
}

pub fn build_gateway_url(
    default_gateway: &str,
    resume_url: Option<&str>,
    session_id: Option<&str>,
) -> String {
    resume_url
        .filter(|s| !s.is_empty() && session_id.is_some())
        .map(|s| {
            if s.contains('?') {
                format!("{s}&encoding=json&v=9")
            } else if s.ends_with('/') {
                format!("{s}?encoding=json&v=9")
            } else {
                format!("{s}/?encoding=json&v=9")
            }
        })
        .unwrap_or_else(|| default_gateway.to_string())
}

fn is_auth_close(code: u16, reason: &str) -> bool {
    if code == 4004 {
        return true;
    }
    if code == 4000 {
        let low = reason.to_lowercase();
        return low.contains("token") || low.contains("auth") || low.contains("decode");
    }
    false
}

fn parse_presence_summary(
    p: &SpacebarPresencePayload,
) -> (String, Option<String>, Option<String>, Option<String>) {
    let status = if p.status.trim().is_empty() {
        "offline".to_string()
    } else {
        p.status.to_lowercase()
    };
    let mut playing: Option<String> = None;
    let mut listening: Option<String> = None;
    let mut activity_text: Option<String> = None;

    for act in &p.activities {
        if act.name.trim().is_empty() {
            continue;
        }
        match act.kind {
            0 => {
                playing = Some(act.name.clone());
                activity_text = Some(format!("Jogando {}", act.name));
            }
            2 => {
                let track = act.details.as_deref().unwrap_or(&act.name);
                listening = Some(track.to_string());
                if activity_text.is_none() {
                    activity_text = Some(format!("Ouvindo {track}"));
                }
            }
            4 => {
                if activity_text.is_none() {
                    activity_text = act.state.clone().or_else(|| Some(act.name.clone()));
                }
            }
            _ => {
                if activity_text.is_none() {
                    activity_text = Some(act.name.clone());
                }
            }
        }
    }
    (status, activity_text, playing, listening)
}

pub fn format_netplay_invite(room_code: &str, game_title: &str) -> String {
    format!(
        "[FRIENDO_NETPLAY:ROOM={}|GAME={}]",
        room_code.trim().to_uppercase(),
        game_title.trim()
    )
}

pub fn extract_netplay_invite(content: &str) -> (Option<String>, Option<String>) {
    let Some(start) = content.find("[FRIENDO_NETPLAY:ROOM=") else {
        return (None, None);
    };
    let rest = &content[start + "[FRIENDO_NETPLAY:ROOM=".len()..];
    let Some(end) = rest.find(']') else {
        return (None, None);
    };
    let inner = &rest[..end];
    if let Some((room, game_part)) = inner.split_once("|GAME=") {
        let room_clean = room.trim().to_string();
        let game_clean = game_part.trim().to_string();
        return (
            if room_clean.is_empty() { None } else { Some(room_clean) },
            if game_clean.is_empty() { None } else { Some(game_clean) },
        );
    }
    let room_clean = inner.trim().to_string();
    (
        if room_clean.is_empty() { None } else { Some(room_clean) },
        None,
    )
}

fn decode_data_url_png(data_url: &str) -> Result<Vec<u8>> {
    let raw_b64 = data_url
        .split_once(',')
        .map(|(_, b)| b)
        .unwrap_or(data_url)
        .trim();
    base64::engine::general_purpose::STANDARD
        .decode(raw_b64)
        .context("Pictoverse PNG base64 inválido")
}

fn spacebar_msg_to_dm(m: SpacebarMessage, api_base: &str) -> DirectMessage {
    let ts = chrono::DateTime::parse_from_rfc3339(&m.timestamp)
        .map(|dt| dt.timestamp_millis())
        .unwrap_or_else(|_| chrono::Utc::now().timestamp_millis());
    let sketch_url = m
        .attachments
        .iter()
        .find(|a| {
            a.filename.to_lowercase().ends_with(".png")
                || a.content_type
                    .as_deref()
                    .map(|ct| ct.starts_with("image/"))
                    .unwrap_or(false)
        })
        .map(|a| a.url.clone());
    let (room_code, game_title) = extract_netplay_invite(&m.content);

    DirectMessage {
        id: m.id,
        channel_id: m.channel_id,
        author_id: m.author.id.clone(),
        author_name: m.author.display_name(),
        author_avatar: m.author.avatar_url(api_base),
        content: m.content,
        sketch_data_url: sketch_url,
        netplay_room_code: room_code,
        netplay_game_title: game_title,
        timestamp: ts,
        reactions: Vec::new(),
    }
}

fn sort_friends(list: &mut [FriendEntry]) {
    let rank = |p: &str| match p {
        "online" => 0,
        "idle" | "away" => 1,
        "dnd" => 2,
        _ => 3,
    };
    list.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| rank(&a.presence).cmp(&rank(&b.presence)))
            .then_with(|| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(id: &str, kind: &str, parent: Option<&str>, pos: i32) -> GuildChannel {
        GuildChannel {
            id: id.into(),
            guild_id: "g".into(),
            name: id.into(),
            kind: kind.into(),
            parent_id: parent.map(Into::into),
            position: pos,
            members: Vec::new(),
        }
    }

    #[test]
    fn channels_follow_categories_text_before_voice() {
        let ordered = order_channels(vec![
            ch("sala-2", "voice", Some("cat-b"), 0),
            ch("cat-b", "category", None, 1),
            ch("geral", "text", None, 3),
            ch("cat-a", "category", None, 0),
            ch("sala-1", "voice", Some("cat-a"), 0),
            ch("chat-a", "text", Some("cat-a"), 5),
        ]);
        let ids: Vec<&str> = ordered.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["geral", "cat-a", "chat-a", "sala-1", "cat-b", "sala-2"]);
        assert_eq!(channel_kind(2), Some("voice"));
        assert_eq!(channel_kind(1), None, "DMs are not server channels");
    }

    #[test]
    fn ready_supplemental_fills_rooms_with_member_names() {
        let sup: SpacebarReadySupplemental = serde_json::from_value(serde_json::json!({
            "guilds": [{"id": "g", "voice_states": [
                {"channel_id": "sala", "user_id": "u1", "self_mute": true, "self_deaf": false,
                 "member": {"nick": null, "user": {"id": "u1", "username": "ana", "global_name": "Ana", "avatar": null}}},
                {"channel_id": "sala", "user_id": "u2", "self_mute": false, "self_deaf": false}
            ]}]
        }))
        .unwrap();
        let mut rooms = HashMap::new();
        for g in &sup.guilds {
            for vs in &g.voice_states {
                apply_voice_state(&mut rooms, vs, "https://x");
            }
        }
        let friends = HashMap::new();
        let names: Vec<String> = rooms["sala"].iter().map(|m| room_member_view(m, &friends, None, &HashMap::new()).name).collect();
        assert_eq!(names, ["Ana", "Alguém"]);
        assert!(rooms["sala"][0].muted);
    }

    #[test]
    fn room_members_without_a_name_are_looked_up_and_shown_by_nick() {
        let mut rooms = HashMap::new();
        for (user, ch) in [("u1", "sala"), ("u2", "sala"), ("me", "sala")] {
            let vs = SpacebarVoiceState { channel_id: Some(ch.into()), user_id: user.into(), ..Default::default() };
            apply_voice_state(&mut rooms, &vs, "https://x");
        }
        let me = SpacebarUser { id: "me".into(), username: "jogador".into(), ..Default::default() };
        let friends = HashMap::new();
        let mut names = HashMap::new();
        assert_eq!(unnamed_room_users(&rooms, &friends, Some(&me), &names), ["u1", "u2"], "the user is never looked up");
        names.insert("u2".to_string(), UserName { name: "Bia".into(), avatar_url: None });
        assert_eq!(unnamed_room_users(&rooms, &friends, Some(&me), &names), ["u1"]);
        let view = rooms_view(&rooms, &friends, Some(&me), &names);
        let shown: Vec<String> = view["sala"].iter().map(|m| m.name.clone()).collect();
        assert_eq!(shown, ["Alguém", "Bia", "jogador"]);
    }

    #[test]
    fn voice_state_updates_move_people_between_rooms() {
        let mut rooms = HashMap::new();
        let vs = |user: &str, ch: Option<&str>, mute: bool| SpacebarVoiceState {
            guild_id: Some("g".into()),
            channel_id: ch.map(Into::into),
            user_id: user.into(),
            self_mute: mute,
            self_deaf: false,
            member: None,
        };
        apply_voice_state(&mut rooms, &vs("ana", Some("sala-1"), false), "https://x");
        apply_voice_state(&mut rooms, &vs("bia", Some("sala-1"), true), "https://x");
        apply_voice_state(&mut rooms, &vs("ana", Some("sala-2"), false), "https://x");
        assert_eq!(rooms["sala-1"].len(), 1);
        assert!(rooms["sala-1"][0].muted);
        assert_eq!(rooms["sala-2"][0].user_id, "ana");
        apply_voice_state(&mut rooms, &vs("bia", None, false), "https://x");
        assert!(!rooms.contains_key("sala-1"), "empty rooms are dropped");
    }

    #[test]
    fn ready_payload_reads_guilds_with_voice_states() {
        let raw = serde_json::json!({
            "session_id": "s",
            "user": { "id": "me", "username": "jogador" },
            "guilds": [{
                "id": "g1", "name": "Friendo", "icon": "abc",
                "channels": [{ "id": "c1", "type": 2, "name": "Sala" }],
                "voice_states": [{ "channel_id": "c1", "user_id": "ana", "self_mute": true }]
            }]
        });
        let ready: SpacebarReadyPayload = serde_json::from_value(raw).unwrap();
        assert_eq!(ready.guilds.len(), 1);
        assert_eq!(ready.guilds[0].voice_states[0].user_id, "ana");
        assert_eq!(
            guild_icon_url("https://x.io/api/v9", "g1", Some("abc")).as_deref(),
            Some("https://x.io/icons/g1/abc.png")
        );
    }

    #[test]
    fn only_a_private_channel_for_one_known_peer_can_bind_the_first_dm() {
        let friend: FriendEntry = serde_json::from_value(serde_json::json!({
            "id": "42", "username": "ana", "displayName": "Ana", "presence": "online",
            "chirperId": "test", "pinned": false
        })).unwrap();
        let mut friends = HashMap::from([(friend.id.clone(), friend)]);
        let channel: SpacebarChannel = serde_json::from_value(serde_json::json!({
            "id": "8", "type": 1, "recipients": [{ "id": "42" }]
        })).unwrap();
        for invalid in [
            SpacebarChannel { kind: 3, ..channel.clone() },
            SpacebarChannel { guild_id: Some("9".into()), ..channel.clone() },
            SpacebarChannel { id: String::new(), ..channel.clone() },
            SpacebarChannel { recipient_ids: vec!["43".into()], ..channel.clone() },
            SpacebarChannel { recipients: vec![], recipient_ids: vec!["43".into()], ..channel.clone() },
        ] {
            assert!(bind_first_dm(&invalid, "84", Some("84"), &mut friends).is_none());
        }
        assert!(bind_first_dm(&channel, "84", None, &mut friends).is_none());
        assert!(bind_first_dm(&channel, "84", Some("85"), &mut friends).is_none());
        assert!(friends["42"].channel_id.is_none());
        let binding = bind_first_dm(&channel, "84", Some("84"), &mut friends).unwrap();
        assert_eq!(serde_json::to_value(binding).unwrap(), serde_json::json!({
            "ownerId": "84", "friendId": "42", "channelId": "8"
        }));
        let later = SpacebarChannel { id: "9".into(), ..channel };
        assert!(bind_first_dm(&later, "84", Some("84"), &mut friends).is_none());
        assert_eq!(friends["42"].channel_id.as_deref(), Some("8"));
    }

    #[test]
    fn private_invite_requires_the_requested_dm() {
        let channel = SpacebarChannel {
            id: "321".into(),
            kind: 1,
            recipient_ids: vec!["42".into()],
            ..Default::default()
        };
        assert_eq!(verified_dm_id(channel.clone(), "42").unwrap(), "321");
        assert!(verified_dm_id(channel.clone(), "43").is_err());
        assert!(verified_dm_id(SpacebarChannel { kind: 3, ..channel.clone() }, "42").is_err());
        assert!(verified_dm_id(SpacebarChannel { id: String::new(), ..channel.clone() }, "42").is_err());
        let expanded = SpacebarChannel {
            recipient_ids: Vec::new(),
            recipients: vec![SpacebarUser { id: "42".into(), ..Default::default() }],
            ..channel
        };
        assert_eq!(verified_dm_id(expanded, "42").unwrap(), "321");
    }

    #[tokio::test]
    async fn offline_invite_is_not_saved_as_a_sent_message_but_chat_still_works() {
        let tmp = std::env::temp_dir().join(format!("friendo_invite_{}", uuid::Uuid::new_v4()));
        let db = Database::open(&tmp).unwrap();
        let vault = SecretVault::new(tmp.clone());
        let mgr = FriendoVoiceManager::new().unwrap();
        let settings = ShellSettings::default();
        let mut opts = SendMessageOptions {
            channel_id: "dm:42".into(),
            content: "Bora?".into(),
            sketch_data_url: None,
            netplay_room_code: Some("ABCD-1234@100.64.0.7:55435".into()),
            netplay_game_title: Some("Teste".into()),
        };
        assert!(mgr.send_message(&db, &vault, &settings, &opts).await.is_err());
        assert!(db.list_chat_messages("dm:42", 50).unwrap().is_empty());
        opts.netplay_room_code = None;
        opts.netplay_game_title = None;
        let msg = mgr.send_message(&db, &vault, &settings, &opts).await.unwrap();
        assert!(msg.id.starts_with("local_"));
        assert_eq!(db.list_chat_messages("dm:42", 50).unwrap().len(), 1);
        drop(db);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn netplay_invite_round_trip() {
        let formatted = format_netplay_invite("abcd-1234", "Monster Hunter Freedom Unite");
        let full_msg = format!("Bora jogar?\n{formatted}");
        let (code, game) = extract_netplay_invite(&full_msg);
        assert_eq!(code.as_deref(), Some("ABCD-1234"));
        assert_eq!(game.as_deref(), Some("Monster Hunter Freedom Unite"));
    }

    #[test]
    fn gateway_resume_url_handles_trailing_slash() {
        let base_gw = "wss://voice.example/?encoding=json&v=9";
        assert_eq!(
            build_gateway_url(base_gw, Some("wss://voice.example/"), Some("s1")),
            "wss://voice.example/?encoding=json&v=9"
        );
        assert_eq!(
            build_gateway_url(base_gw, Some("wss://voice.example"), Some("s1")),
            "wss://voice.example/?encoding=json&v=9"
        );
        assert_eq!(
            build_gateway_url(base_gw, None, None),
            base_gw
        );
    }

    #[test]
    fn gateway_starts_from_a_plain_thread_like_the_app_setup() {
        // The app's setup is not inside a Tokio runtime: this used to panic with
        // "there is no reactor running" and close the launcher on startup.
        let tmp = std::env::temp_dir().join(format!("friendo_fv_gw_{}", uuid::Uuid::new_v4()));
        let db = Arc::new(Database::open(&tmp).unwrap());
        let mgr = FriendoVoiceManager::new().unwrap();
        mgr.start_gateway(
            "token".into(),
            "ws://127.0.0.1:9/".into(),
            "http://127.0.0.1:9".into(),
            None,
            db,
            Arc::new(crate::social::win_notifs::NotificationHub::new()),
        );
        mgr.stop_gateway();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn offline_profile_builds_from_local_sqlite_without_login() {
        let tmp = std::env::temp_dir().join(format!("friendo_fv_test_{}", uuid::Uuid::new_v4()));
        let db = Database::open(&tmp).unwrap();
        let mgr = FriendoVoiceManager::new().unwrap();
        let settings = ShellSettings::default();
        let profile = mgr.build_profile(&db, &settings, false, None);
        assert_eq!(profile.display_name, "Jogador");
        assert!(!profile.connected_friendo_voice);
        assert_eq!(profile.chirper_id, "friendo_crimson");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn derives_gateway_and_media_from_api_url_and_uses_official_defaults() {
        assert_eq!(require_api_base("").unwrap(), DEFAULT_SPACEBAR_API);
        assert_eq!(require_api_base("https://voice.example/api").unwrap(), "https://voice.example/api/v9");
        assert_eq!(require_media_base("   ").unwrap(), DEFAULT_FRIENDO_VOZ_BASE);
        let (gw, media) = derive_endpoints_from_api("https://voice.example/api/v9");
        assert_eq!(gw, "wss://voice.example/?encoding=json&v=9");
        assert_eq!(media, "https://voice.example");
    }

    #[test]
    fn extracts_session_from_utf8_and_utf16le_leveldb_chunks() {
        let utf8_chunk = b"prefix\x00fv_session\x01{\"token\":\"tok_1234567890abcdef\",\"email\":\"user@example.com\",\"apiBase\":\"https://voice.example/api/v9\"}tail";
        let s1 = extract_session_from_chunk(utf8_chunk).expect("utf8 fv_session");
        assert_eq!(s1.token, "tok_1234567890abcdef");
        assert_eq!(s1.email.as_deref(), Some("user@example.com"));
        assert_eq!(s1.api_url, "https://voice.example/api/v9");

        let legacy_json = r#"{"currentuser":"42","users":{"42":{"token":"legacy_token_0987654321","email":"legacy@example.com"}}}"#;
        let mut u16_chunk = b"hdr_userinfos\x00".to_vec();
        for u in legacy_json.encode_utf16() {
            u16_chunk.extend_from_slice(&u.to_le_bytes());
        }
        let s2 = extract_session_from_chunk(&u16_chunk).expect("utf16le userinfos");
        assert_eq!(s2.token, "legacy_token_0987654321");
        assert_eq!(s2.email.as_deref(), Some("legacy@example.com"));
        assert_eq!(s2.api_url, DEFAULT_SPACEBAR_API);
    }

    #[test]
    fn stale_join_after_leave_never_overwrites_state_or_sends_voice_state() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
            let (got_req_tx, got_req_rx) = tokio::sync::oneshot::channel::<()>();

            // Fake media server that holds the token response until leave_voice_channel runs.
            let server = tokio::spawn(async move {
                if let Ok((mut sock, _)) = listener.accept().await {
                    use tokio::io::{AsyncReadExt, AsyncWriteExt};
                    let mut buf = [0u8; 512];
                    let _ = sock.read(&mut buf).await;
                    let _ = got_req_tx.send(());
                    let _ = release_rx.await;
                    let body = r#"{"token":"tok_late","url":"wss://voice.example"}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                }
            });

            let tmp = std::env::temp_dir().join(format!("friendo_fv_race_{}", uuid::Uuid::new_v4()));
            let vault = SecretVault::new(tmp.clone());
            vault.set_secret(VAULT_TOKEN_KEY, "test_token").unwrap();
            let settings = ShellSettings {
                friendo_voice_media_url: format!("http://{addr}"),
                ..Default::default()
            };

            let mgr = Arc::new(FriendoVoiceManager::new().unwrap());
            let (gw_tx, mut gw_rx) = mpsc::unbounded_channel::<GatewayCommand>();
            *mgr.gateway_tx.lock().unwrap() = Some(gw_tx);

            let mgr_join = Arc::clone(&mgr);
            let join_task = tokio::spawn(async move {
                mgr_join
                    .join_voice_channel(&vault, &settings, "ch_old", "Sala Antiga", Some("g1"))
                    .await
            });

            got_req_rx.await.unwrap();
            let left = mgr.leave_voice_channel();
            assert!(!left.connected);
            let _ = release_tx.send(());

            let (state, token) = join_task.await.unwrap().unwrap();
            assert!(!state.connected, "stale join must not re-mark voice state connected");
            assert!(token.is_none(), "stale join must not return a LiveKit token");
            assert!(!mgr.voice_state().connected);
            assert!(mgr.active_voice_channel_id.lock().unwrap().is_none());

            // Only the leave VoiceState(None) should have been queued on the gateway, never ch_old.
            let mut sent_channels = Vec::new();
            while let Ok(cmd) = gw_rx.try_recv() {
                if let GatewayCommand::VoiceState { channel_id, .. } = cmd {
                    sent_channels.push(channel_id);
                }
            }
            assert_eq!(sent_channels, vec![None]);

            let _ = server.await;
            let _ = std::fs::remove_dir_all(&tmp);
        });
    }

    #[test]
    #[ignore = "read-only local check against installed Friendo Voice desktop app (never logs secrets)"]
    fn detects_and_extracts_installed_friendo_voice_session() {
        assert!(detect_installed_app(), "Friendo Voice app directory not detected");
        let sess = extract_installed_app_session().expect("session should be readable from installed Friendo Voice LevelDB");
        assert!(sess.token.len() >= 16);
        assert!(sess.api_url.starts_with("https://") && sess.api_url.ends_with("/api/v9"));
    }
}
