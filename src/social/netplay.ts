import type { FriendEntry, NetplayRoom } from "../types";

export interface PlayInvite {
  code: string;
  ip: string;
  port: number;
  full: string;
}

/** The native host advertises a Tailscale IPv4 address, never a web URL or a bare room code. */
export function parsePlayInvite(raw: string): PlayInvite | null {
  const m = /^([a-z0-9]{4})-?([a-z0-9]{4})@(100\.\d{1,3}\.\d{1,3}\.\d{1,3}):([1-9]\d{0,4})$/i.exec(raw.trim());
  if (!m) return null;
  const ip = m[3];
  const octets = ip.split(".");
  const port = Number(m[4]);
  if (octets.some((v) => v !== String(Number(v)) || Number(v) > 255) ||
      Number(octets[1]) < 64 || Number(octets[1]) > 127 || port > 65535) return null;
  const code = `${m[1]}-${m[2]}`.toUpperCase();
  return { code, ip, port, full: `${code}@${ip}:${port}` };
}

/** A room can change between opening the invite picker and confirming. */
export function matchesRoom(invite: PlayInvite, room: NetplayRoom): boolean {
  return invite.code === room.roomCode && invite.ip === room.hostVirtualIp && invite.port === room.port;
}

/** Only actual friends are candidates. Being in a voice room alone isn't an invitation. */
export function inviteTargets(friends: FriendEntry[], me: string, inCall: Set<string>) {
  return friends
    .filter((f) => f.id && f.id !== me && f.presence !== "invisible")
    .map((friend) => {
      const here = inCall.has(friend.id);
      const offline = friend.presence === "offline";
      const status = here ? "Na chamada" : offline ? "Offline" : friend.playingGameTitle ? "Jogando" :
        friend.presence === "online" ? "Online" : friend.presence === "away" ? "Ausente" : "Ocupado";
      return { friend, status, rank: here ? 0 : offline ? 2 : 1 };
    })
    .sort((a, b) => a.rank - b.rank || a.friend.displayName.localeCompare(b.friend.displayName, "pt-BR"));
}

/** Room creation is local; do not claim the emulator or the remote player is connected. */
export function emulatorHint(room: NetplayRoom): string {
  switch (room.emulatorId.trim().toLowerCase()) {
    case "retroarch":
      return "Usem o mesmo núcleo e a mesma versão do jogo no RetroArch.";
    case "ppsspp":
      return "Se a partida não aparecer, confiram a rede Ad Hoc e a porta no PPSSPP.";
    case "dolphin":
      return "Confiram a conexão direta no NetPlay do Dolphin.";
    case "azahar":
    case "citra":
      return `No menu Multiplayer do emulador, usem a conexão direta em ${room.hostVirtualIp}:${room.port}.`;
    case "ryujinx":
      return `Ativem o modo LDN no Ryujinx com a senha FRIENDO-${room.roomCode.replace("-", "")}.`;
    default:
      return "O launcher só abre este emulador. Configurem o modo online nele, se disponível.";
  }
}
