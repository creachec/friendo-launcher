"""Foley, interaction gestures, earcons and miniature characters for Friendo."""
import sys
import numpy as np
import soundfile as sf
from studio import OUT, SR, TAU, Room, band, breath, clock, gate, sin, exp, hz

# Gesture surfaces. Slots: move, select, return, shoulder, enter panel, exit panel.
SURFACES = {
    "orbit": ("tine", -2, 355, "orbit_tick orbit_select orbit_back orbit_tab orbit_open close"),
    "lumen": ("glass", 0, 1420, "lumen_tick lumen_select lumen_back lumen_tab lumen_open shop_close"),
    "classic": ("steel", 3, 810, "nav_cursor nav_select nav_back switch_shortcut_xmb window_chat nav_close"),
    "velvet": ("nylon", -5, 535, "velvet_tick confirm velvet_back velvet_tab velvet_open velvet_close"),
    "vita": ("porcelain", 2, 1200, "nav_cursor2 vita_select nav_cancel vita_page_navigate vita_open vita_menu_close"),
    "covers": ("felt", -4, 645, "covers_tick covers_select covers_back covers_tab covers_open covers_close"),
    "bubble": ("glass", 5, 1750, "crystal_tick crystal_select crystal_back nav_page_swipe nav_open crystal_close"),
    "chiptune": ("chip", -7, 945, "pixel_tick pixel_select pixel_back pixel_tab pixel_open pixel_close"),
    "nuke": ("reactor", -8, 262, "nuke_tick nuke_select nuke_back nuke_tab nuke_open nuke_close"),
    "desk": ("wood", -1, 1080, "desk_tick desk_select desk_back desk_tab desk_open desk_close"),
}


def room(name, duration):
    return Room(duration, int.from_bytes(name.encode(), "little"))


def save(r, name, level=.146, tail=.52):
    x = r.mix(tail)
    t = np.arange(len(x))/SR
    x = band(x.T, 68, 14800).T * gate(t,.00055,min(.026,t[-1]*.22))[:,None]
    # Match the loudest 50 ms (the app also limits raw peaks and RMS).
    w = round(SR*.05)
    blocks = np.pad(x,((0,-len(x)%w),(0,0))).reshape(-1,w,2)
    power = np.sqrt(np.mean(blocks**2,axis=1)).max()
    x *= min(level/power, .72/abs(x).max())
    sf.write(OUT/(name+".ogg"), x, SR, subtype="VORBIS", compression_level=.38)


def contact(r, start, freq, gain, pan=0, length=.055):
    """Short finger contact, two vibrating surfaces and the latch behind them."""
    t = clock(length)
    x = breath(r.rng,t,1400,6700)*exp(-445*t)*.61
    for k,amp,d in [(1,1,83),(1.68,.52,145),(3.47,.32,246)]:
        x += amp*sin(TAU*k*freq*t+.45*exp(-220*t))*exp(-d*t)
    r.add(start,x*gate(t,.0006,.009),gain,pan,.085)


def swoop(r, start, duration, low, high, gain, pan=0, air=.22):
    t = clock(duration)
    u = t/duration
    f = low*(high/low)**(.5-.5*np.cos(np.pi*u))
    p = TAU*np.cumsum(f)/SR
    y = sin(p+.28*sin(p)) + air*breath(r.rng,t,900,6200)
    r.add(start,y*sin(np.pi*u)**1.65,gain,pan,.15)


def navigation(only=()):
    for pack,(kind,shift,body,names) in SURFACES.items():
        if only and pack not in only:
            continue
        for idx,name in enumerate(names.split()):
            duration = [.062,.238,.186,.109,.325,.237][idx]
            r = room(name,duration)
            down = idx in (2,5)
            contact(r,0,body*(.76 if down else 1),.78 if idx==0 else .51)
            if idx==0:
                contact(r,.009,body*.57,.31,.08)
                swoop(r,.001,.034,body*.67,body*.38,.38,air=.09)
                if pack in ("bubble","vita"):
                    swoop(r,.004,.031,530,1250,.5,air=.018)
            elif idx==3:
                # A quick pass of air and a detent. 109 ms including the release.
                swoop(r,0,.079,body*.34,body*.83,.36,-.17,.54)
                contact(r,.042,body*1.38,.62,.18)
                r.play(kind,69+shift,.043,.078,.45,.16,.12)
            else:
                gestures = {1:[(0,66),(.046,73)],2:[(0,64),(.041,57)],
                            4:[(0,54),(.04,61),(.091,69)],5:[(0,69),(.054,54)]}
                for i,(when,n) in enumerate(gestures[idx]):
                    length = duration-when
                    r.play(kind,n+shift,when,length,.67 if i==0 else .52,(i-1)*.15,.23)
                if pack in ("bubble","vita"):
                    swoop(r,.009,.084,890 if down else 390,310 if down else 1060,.4,air=.03)
                if idx>=4:
                    swoop(r,0,.153,370 if down else 115,125 if down else 370,.39,.07,.43)
                if pack=="nuke":
                    # A relay closes under the note.
                    contact(r,.022,148,.66,.12)
                    swoop(r,.004,.12,96 if not down else 170,58,.62,air=.5)
                if pack=="covers":
                    contact(r,.031,1630,.39,-.37)
                    contact(r,.057,812,.24,.29)
            save(r,name,[.136,.149,.142,.144,.142,.13][idx],.23)


def detonation():
    """Nuke launches a game: the core charges, holds its breath and goes off."""
    r = room("nuke_launch",2.2)
    swoop(r,0,.92,70,1180,.34,-.2,.5)
    swoop(r,.05,.86,105,590,.3,.24,.2)
    for i in range(9):
        contact(r,.52*(1-(1-i/9)**1.8)+.02,900+170*i,.2+.03*i,-.4+.1*i)
    t = clock(1.6)
    phase = TAU*np.cumsum(38+128*exp(-9*t))/SR
    boom = np.tanh(2.1*sin(phase))*exp(-2.5*t)
    boom += .72*breath(r.rng,t,70,620)*exp(-4.2*t) + .2*breath(r.rng,t,900,5200)*exp(-11*t)
    r.add(.6,boom*gate(t,.002,.3),1.15,0,.42)
    for i,n in enumerate([30,37,42,49]):
        r.play("reactor",n,.6+.006*i,1.5,.42,-.3+.2*i,.5)
    for i,n in enumerate([78,85,90]):
        r.play("glass",n,.74+.11*i,1.1,.1,.5-.4*i,.7)
    save(r,"nuke_launch",.165,1.5)


def signatures():
    # The two intermediate transients line up with the splash at 650 / 1450 ms.
    for name,kind,shift in [("boot_3","tine",0),("boot_vita","porcelain",2)]:
        r = room(name,2.54)
        contact(r,.003,865,.46)
        swoop(r,0,.46,84,210,.38,air=.14)
        for n in [38,57,61,64]:
            r.play("pad",n+shift,.018,2.37,.36,(n-54)/32,.48)
        for i,(when,n) in enumerate([(.034,66),(.29,69),(.65,76),(1.45,74)]):
            r.play(kind,n+shift,when,1.05,.75,(-.29,.21,.12,0)[i],.48)
            r.play("glass",n+shift+12,when+.012,.82,.19,.36-i*.19,.58)
        swoop(r,.87,.62,180,550,.105,-.1,.86)
        r.play("felt",50+shift,1.45,.98,.69,0,.39)
        save(r,name,.156,1.55)
    for name,kind,notes in [
        ("launch_chime","steel",[42,54,61,69,76]),("bubble_launch","porcelain",[45,52,59,66,73]),
        ("enter","tine",[59,66,74,78]),("profile_tab","glass",[47,54,62,69,78,85]),
        ("omo_welcome","felt",[54,61,69,71])]:
        trophy = name in ("enter","profile_tab")
        r = room(name,1.29 if trophy else 1.02)
        contact(r,0,420,.41)
        swoop(r,0,.31,120,480 if trophy else 850,.35,air=.37)
        for i,n in enumerate(notes):
            start = i*(.085 if trophy else .045)
            r.play(kind,n,start,.76,.64,-.36+.16*i,.46)
            if i==len(notes)-1:
                r.play("tine",n-12,start+.016,.78,.58,.1,.31)
                r.play("glass",n+7,start+.043,.57,.2,-.31,.55)
        r.play("bass",notes[0],.21,.61,.67,0,.14)
        save(r,name,.155,1.16)
    for name,kind,notes in [
        ("notif_banner","glass",[71,66,73]),("notif_chat","wood",[66,76]),
        ("chat_send","porcelain",[61,69]),("nav_friend","nylon",[69,73,78]),
        ("error_popup","wood",[54,53]),("overlay_pause","tine",[47,59,66]),
        ("peel_fast","felt",[54,64])]:
        r = room(name,.27 if name in ("peel_fast","chat_send") else .46)
        for j,n in enumerate(notes):
            r.play(kind,n,j*.068,.31,.85,(j-1)*.12,.28)
        if name=="error_popup":
            for at in (0,.098):
                contact(r,at,409,.62)
                swoop(r,at,.109,242,150,.47,air=.09)
        elif name=="peel_fast":
            swoop(r,.002,.219,175,555,.53,.1,.81)
        elif name=="overlay_pause":
            swoop(r,.002,.15,462,122,.61,air=.21)
        else:
            contact(r,.001,1320,.33)
        save(r,name)


# Each character retains its contour across variants. The last pitch, spacing,
# resonance and stereo response change as if answering a slightly different call.
CHARACTERS = {
    "angel": (4,"tine",[66,69,76,74],.069),
    "somarix": (3,"glass",[78,73,76],.086),
    "usagi": (5,"flute",[69,64,71],.104),
    "ishii": (9,"chip",[76,71,78,83],.056),
    "sora": (1,"steel",[72,79,83,86],.077),
    "tonic": (4,"porcelain",[77,84,81],.064),
    "makoto": (3,"felt",[55,62,71,74],.086),
    "lyn": (3,"nylon",[83,78,81],.053),
    "marlix": (4,"chip",[59,66,73,71],.074),
    "redead": (8,"glass",[50,57,53],.114),
    "rubeme": (6,"steel",[74,77,86,81],.062),
    "furogii": (3,"wood",[64,60,69],.097),
}


def chirpers():
    for key,(count,kind,notes,step) in CHARACTERS.items():
        for v in range(count):
            name = f"{key}_{v+1}"
            gap = step*[1,.94,1.08,.91][v%4]
            r = room(name,gap*len(notes)+(.38 if key=="redead" else .267))
            for i,n in enumerate(notes):
                when = i*gap+(gap*.3 if i==2 and v%2 else 0)
                n += [0,2,-3,5,-2,3,-5,1,4][v]
                last = i==len(notes)-1
                pan = r.rng.uniform(-.23,.23)
                length = .32 if last or kind in ("felt","glass","steel") else gap*1.6
                r.play(kind,n,when,length,.81,pan,.36)
                if key=="furogii":
                    swoop(r,when,.112,hz(n)*.49,hz(n)*1.45,.83,pan,.083)
                elif key in ("marlix","usagi"):
                    r.play("tine",n+7,when+gap*1.55,.17,.24,-pan,.43)
                elif key=="redead":
                    r.play("glass",n+12,when+.014,.41,.26,-pan,.55)
                elif last:
                    r.play("tine",n-12,when+.012,.31,.49,-pan,.26)
            if key=="lyn":
                swoop(r,0,.102,960,1890,.42,air=.55)
            save(r,name,.14)


if __name__ == "__main__":
    packs = sys.argv[1:]
    navigation(packs)
    if not packs or "nuke" in packs:
        detonation()
    if not packs:
        signatures()
        chirpers()
