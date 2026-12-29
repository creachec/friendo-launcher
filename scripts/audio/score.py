"""Friendo menu score. Render from scratch with python scripts/audio/score.py."""
import subprocess
import sys

import numpy as np
from studio import OUT, SR, TAU, Room, band, breath, clock, gate, sin, exp

# Bass and close upper voicings. Lowercase letters indicate minor chords.
CHORDS = {
    "D": (38,54,57,61,64), "G": (43,54,57,59,62), "b": (35,54,57,61,62),
    "e": (40,55,59,62,66), "f": (42,52,57,61,64), "A": (33,55,59,62,64),
    "a": (33,55,59,61,64), "F": (42,52,58,61,64), "g": (43,53,58,62,64),
    "B": (35,51,57,61,66), "C": (36,55,59,62,66), "s": (37,52,57,59,64),
    "r": (42,54,57,62,64), "h": (40,55,57,61,66), "p": (38,55,59,62,66),
}
# Each phrase covers two bars. Entries are (beat, pitch, held beats).
# The falling second after the leap (F# A E D) also closes the boot animation.
PHRASES = {
    "a": [(0,66,.72),(.76,69,.4),(1.5,76,1.25),(3.25,74,1.6),(5.5,71,.46),(6,69,1.1)],
    "b": [(.5,64,1),(2,66,.6),(2.75,69,1.4),(4.5,66,.6),(5.25,64,.52),(6,61,1.3)],
    "c": [(1,71,.45),(1.5,73,.45),(2,74,1.35),(4,69,1.4),(6.5,66,.64)],
    "d": [(0,76,.62),(.75,74,1.8),(3.5,71,.46),(4,69,.83),(5.5,64,1.7)],
    "e": [(.25,71,1.65),(2.5,69,.8),(3.5,66,.7),(5.5,64,1.7)],
    "f": [(0,69,1.35),(1.5,66,.6),(2.5,64,.9),(4,62,2.55)],
    "g": [(.5,78,.8),(1.5,76,.9),(3,73,.6),(3.75,71,1.8),(6,69,.67)],
    "h": [(0,62,.45),(.75,66,.45),(1.5,71,.45),(2.25,69,1.1),(4.75,66,.57),(5.5,64,1.2)],
    "i": [(.5,64,.4),(1,69,.7),(2.25,71,.42),(3,73,.8),(4.5,76,.67),(5.5,73,.4),(6,69,1)],
    "j": [(0,59,1.65),(2,62,.85),(3,66,1.9),(5.5,64,1.65)],
    "k": [(.75,74,.4),(1.5,71,.75),(2.5,69,.33),(3,66,.8),(4.5,64,.65),(5.25,66,.52),(6,69,1)],
    "l": [(0,69,.5),(1,71,.5),(1.75,74,.75),(2.75,76,.45),(4,78,1.5),(6,76,1)],
    "m": [(0,66,2.5),(3,64,.6),(4,59,2.8)],
    "n": [(.5,67,1.3),(2,71,1.5),(4,73,1.1),(5.5,69,1.65)],
    "o": [(0,62,1.6),(2.5,64,1.1),(4.5,69,2.3)],
    "p": [(0,71,.45),(.75,66,.56),(1.5,62,.45),(2,64,1),(4.5,66,1.25),(6,62,1.2)],
    "-": [],
}
# stem, title, bpm, transposition, harmony, melody, lead, answer, rhythm, room decay
SCORES = [
    ("orbit","Depois da chuva",84,-2,"bGDr eGAs bfrG ehFA Gfbe CrGA bGDf eGAa",
     "a-cb j-gd n-eh ak-f","tine","steel","pulse",2.9),
    ("lumen","Maré de vidro",68,0,"DpGs bfrG eGDa Gpre CGDb eGAg DrGs bGAa",
     "a-mo -deg n-o- ac-f","felt","glass","drift",4.5),
    ("default","Luz de camarim",78,-5,"Gfbe eAFr GgDr bBea CGrb eGFa Gfbe GgDA",
     "eh-b ak-f n-jh ed-b","nylon","tine","late",1.9),
    ("classic","Entre antenas",74,3,"eGbr DfGA bGrs eGFA CGDr ebaA DpGe GfAa",
     "j-d- am-c n-o- l-ef","steel","flute","tide",3.7),
    ("usagi","Pulo de pedra",96,2,"Dseb Gref bGDA ebAa GgDb GerA Dseb GrAa",
     "h-kf pi-c e-nd hak-","porcelain","nylon","skip",1.6),
    ("covers","Última sessão",72,-4,"bfer GDAF bDep CrGA eGrs bGea bfrG eGAF",
     "m-jo c-e- n-l- m-d-","bow","felt","wide",3.6),
    ("chiptune","Crédito extra",104,-7,"bGDA bGef Grbs eGAF CGDb eGAA bGDA bGeF",
     "pika h-ck n-gd piha","chip","tine","pixel",1.5),
    ("bubble","Sol na janela",88,5,"Gref Dseb Gfbe GgDa eGDs Gref Gref GgDa",
     "ka-h ed-o n-b- kahf","glass","wood","brush",2.4),
    ("nuke","Massa crítica",90,-6,"bbGG eebf bbDs GAbb eeGG ssbf bbGA eGbb",
     "m-j- a-mo j-ne m-a-","bow","tine","fission",4.2),
    ("desk","Abajur aceso",80,-3,"GDbr eAfb Grea bGDA DGef GrCA GDbr eGAa",
     "nf-e j-ob d-gm nf-o","felt","nylon","late",2.4),
]

# Sixteenth-note drum patterns. Offbeat ghost strokes vary over the form.
BEATS = {
    "pulse": ([0,7,10],[4,12],[2,5,6,10,13,14],.055),
    "late": ([0,6,10],[3,9,12],[2,4,6,8,10,12,14],.088),
    "skip": ([0,6,11],[4,12],[0,3,6,9,12,14],.04),
    "pixel": ([0,6,8,11],[4,12],[2,6,10,14,15],.012),
    "brush": ([0,10],[6,12],[2,6,9,14],.047),
    "tide": ([0],[10],[6,14],.025),
    "wide": ([0],[],[],0),
    "drift": ([],[],[],0),
    "fission": ([0,3,10],[8],[2,6,11,14],0),
}


def percussion(r, kind, start, level, pan, style):
    t = clock(.44)
    if kind == "kick":
        x = sin(TAU*(51*t+2.85*(1-exp(-36*t))))*exp(-10*t)
        x += .18*breath(r.rng,t,600,2500)*exp(-140*t)
        x += .23*sin(TAU*105*t)*exp(-21*t)
    elif kind == "rim":
        x = .78*sin(TAU*185*t)*exp(-32*t) + .36*sin(TAU*361*t)*exp(-46*t)
        x += .66*breath(r.rng,t,1300,7200)*exp(-25*t)
        if style in ("late","skip","brush"):
            x = .57*x + .75*sin(TAU*781*t)*exp(-62*t)
        else:
            x += .31*breath(r.rng,t,820,4600)*exp(-19*t)*np.minimum(1, t/.014)
    else:
        x = breath(r.rng,t,5400,12500)*exp(-r.rng.uniform(26,49)*t)
    r.add(start, x*gate(t,.001,.04), level, pan, .045 if kind=="kick" else .29)


def arrange(score):
    stem,title,bpm,shift,harmony,phrases,lead,reply,style,tail = score
    harmony,phrases = harmony.replace(" ",""),phrases.replace(" ","")
    assert len(harmony) == 32 and len(phrases) == 16
    b = 60/bpm
    r = Room(128*b, sum(map(ord,stem)), True)
    rand = r.rng.uniform
    kicks,rims,hats,swing = BEATS[style]
    quiet = style in ("wide","tide","drift")
    for bar,name in enumerate(harmony):
        bass,*chord = [v+shift for v in CHORDS[name]]
        if bass < 30:
            bass += 12
        start = 4*b*bar
        energy = [.62,.84,1,.86,.36,.72,1,.63][bar//4]
        # Swell from the pickup into a wider middle eight.
        if bar in (0,8,16,24):
            t = clock(2*b)
            y = breath(r.rng,t,620,5400)*gate(t,1.8*b,.15*b)
            r.add(start-1.87*b,y,.032,rand(-.6,.6),.64)
        for j,note in enumerate(chord):
            p = [-.45,.35,-.24,.55][j]
            r.play("pad",note,start-.18+rand(-.065,.065),4*b+1.18,
                   (.29 if quiet else .18)*rand(.77,1),p,.49)
        if style=="drift" or (style=="wide" and bar<8):
            r.play("bow",bass+12,start,4*b+.21,.24,0,.32)
        if style=="fission":
            r.play("bow",bass+12,start,4*b+.3,.2,-.2,.4)
            r.play("bow",bass+19,start+.02,4*b+.3,.09,.35,.5)
            # The counter: stray clicks that crowd together as the energy rises.
            for _ in range(int(3+9*energy)):
                t = clock(.02)
                tick = breath(r.rng,t,1800,7600)*exp(-420*t)
                r.add(start+4*b*rand(0,1),tick*gate(t,.0004,.006),.05*rand(.4,1),rand(-.8,.8),.5)
        # Muted electric bass, with an octave or fifth pickup.
        r.play("bass",bass,start+.014,(3.9 if quiet else 2.18)*b,.39+.13*energy,0,.036)
        if not quiet and energy > .45:
            r.play("bass",bass+(7 if bar%4==2 else 12),start+2.51*b,.6*b,.26,0,.04)
            if bar%4 != 3:
                r.play("bass",bass,start+3.24*b,.65*b,.36,0,.04)
        # Accompaniment idioms, individually voiced rather than a repeating arpeggio.
        if style in ("late","pulse","brush"):
            slots = {"late":[0,.75,1.75,2.5,3.5],"pulse":[0,1.75,3],"brush":[.5,2.25,3]}[style]
            for k,beat in enumerate(slots):
                if k and (energy<.46 or (k+bar)%5==0):
                    continue
                for j,note in enumerate(chord[1 if k else 0:]):
                    r.play("tine" if style!="brush" else "nylon",note,
                           start+beat*b+.014*j+rand(-.009,.009),b*(1.8 if k==0 else .68),
                           (.155 if not k else .096)*rand(.8,1.1),-.36+.17*j,.24)
        if style in ("tide","skip","pixel","drift","wide","fission") or (style=="pulse" and 8<=bar<16):
            pattern = {"tide":[0,2,3,1,2,4],"skip":[0,3,2,4],"pixel":[1,2,3,4,2,1,3,2],
                       "drift":[0,2,4],"wide":[0,3,2],"pulse":[0,2,3,4],
                       "fission":[0,0,2,0,1,0,3,2]}[style]
            kind = {"tide":"nylon","skip":"wood","pixel":"chip","drift":"felt",
                    "wide":"steel","pulse":"porcelain","fission":"reactor"}[style]
            for j,idx in enumerate(pattern):
                if j and (energy<.45 or (bar*3+j)%7==2):
                    continue
                beat = j*(.5 if len(pattern)>=6 else .75 if not quiet else 1.25)
                if j%2:
                    beat += swing
                r.play(kind,(chord+[chord[0]+12])[idx],start+b*beat+rand(-.009,.009),
                       .27 if kind=="chip" else 1.54, (.11 if kind=="chip" else .21)*rand(.73,1.07),
                       .43 if j%2 else -.47,.36)
        if bar%8 in (3,7) and style in ("pulse","tide","drift","wide","brush"):
            r.play("glass",chord[-1]+12,start+2.75*b,2.5,.106,.51,.65)
        if energy>.45 and (bar%8 != 7 or style=="pixel"):
            for inst,steps,level in [("kick",kicks,.68),("rim",rims,.24),("hat",hats,.074)]:
                for idx in steps:
                    if bar<4 and idx>0 and inst!="hat":
                        continue
                    beat = idx/4 + (swing if idx%2 else 0)
                    pan = {"kick":0,"rim":-.14,"hat":.34}[inst]
                    percussion(r,inst,start+beat*b+rand(-.006,.006),level*energy*rand(.78,1.13),pan,style)
            if bar%4==2 and not quiet:
                percussion(r,"rim",start+(3.75+swing)*b,.075,.37,style)
        if bar%2:
            continue
        phrase = phrases[bar//2]
        main = bar%8 in (0,4)
        kind = lead if main else reply
        for j,(beat,pitch,hold) in enumerate(PHRASES[phrase]):
            when = start+b*beat+rand(-.012,.012)
            note = pitch+shift
            if style=="brush" and kind=="glass":
                note -= 12
            if style=="wide" and kind=="bow":
                note -= 12
            sustain = kind in ("bow","flute","chip")
            length = hold*b + (.13 if sustain else 1.13)
            level = .34 if sustain else .51
            if kind=="wood":
                level = .39
            r.play(kind,note,when,length,level*rand(.79,1.04),-.09 if main else .21,.44)
            if bar in (10,24,26) and hold>1 and kind!="chip":
                r.play("tine",note-12,when+.037,length,.145,-.33,.51)
    x = r.mix(tail,.75*b)
    # Circular guard region for the mastering filters. Leave headroom for UI cues.
    x = band(np.pad(x,((SR,SR),(0,0)),mode="wrap").T,30,15100).T[SR:-SR]
    x = .82*np.tanh(.16*x/np.std(x))
    x *= min(.076/np.std(x),.69/abs(x).max())
    path = OUT / "bgm" / (stem+".mp3")
    subprocess.run(["ffmpeg","-y","-v","error","-f","f32le","-ar",str(SR),"-ac","2","-i","-",
                    "-codec:a","libmp3lame","-q:a","4","-metadata","title="+title,
                    "-metadata","artist=Friendo Launcher",str(path)],input=x.astype("<f4").tobytes(),check=True)
    print(stem, round(len(x)/SR,2), round(np.std(x),4), round(abs(x).max(),3), flush=True)


if __name__ == "__main__":
    for track in SCORES:
        if len(sys.argv)==1 or track[0] in sys.argv:
            arrange(track)
