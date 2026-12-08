# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Thin, source-checked music21 normalization for ABC, kern, MuseData and MEI.

The original artifact remains evidence. Comparisons establish preservation of
the parser's musical events, not recognition of every editorial source token.
No notation reconstruction may stretch pickups or silently create voices.
"""
from fractions import Fraction as F
from copy import deepcopy
import hashlib
from pathlib import Path
from tempfile import TemporaryDirectory

from lxml import etree
import music21
from music21 import converter, duration, instrument, spanner, stream, tie

from .ready_package import _require
from .ready_time import index_musicxml


def _fraction(value):
    return F(value).limit_denominator(1048576)


def _write(score,path):
    score.write('musicxml',fp=path,makeNotation=False)


def verify_score(contents,proof):
    """Compare every normalized occurrence with facts captured before export."""
    exact=index_musicxml(contents)
    root=etree.fromstring(contents)
    elements={n.get('id'):n for n in root.findall('.//note')}
    _require(len(elements)==len(exact.notes) and None not in elements,'source note identifiers were lost or duplicated')
    actual={n.id:n for n in exact.notes}
    expected={n['id']:n for n in proof['notes']}
    _require(set(actual)==set(expected),'source note occurrence set changed during normalization')
    voices,reverse={},{}
    for identity,wanted in expected.items():
        n=actual[identity]
        pitch=None if n.kind=='rest' else [n.pitch['step'],str(F(n.pitch['alter'])),int(n.pitch['octave'])]
        found=dict(part=n.part,at=str(n.at*4),duration=str(n.duration*4),pitch=pitch,
            ties=sorted(n.ties),grace=n.grace,measure=n.measure)
        _require(all(found[k]==wanted[k] for k in found),'source note pitch, timing, tie, grace, measure or part changed during normalization')
        before=(n.part,wanted['voice']);after=(n.part,n.voice)
        _require(before not in voices or voices[before]==after,'source voice split during normalization')
        _require(after not in reverse or reverse[after]==before,'source voices merged during normalization')
        voices[before]=after;reverse[after]=before
        lyrics=[]
        for lyric in elements[identity].findall('lyric'):
            lyrics.append(dict(number=lyric.get('number','1'),text=''.join(t.text or ''
                for t in lyric.findall('text')),syllabic=lyric.findtext('syllabic')))
        _require(lyrics==wanted['lyrics'],'source lyric text, verse or syllabification changed during normalization')
    _require(str(exact.duration*4)==proof['duration_quarters'],'source duration changed during normalization')
    return exact


def _legacy_ties(score,policy):
    corrections=[]
    for part in score.parts:
        events=list(part.recurse().notesAndRests)
        for i,start in enumerate(events):
            if not start.isNote or start.tie is None or start.tie.type not in ('start','continue'):continue
            voice=start.getContextByClass(stream.Voice)
            following=[n for n in events[i+1:] if
                (n.getContextByClass(stream.Voice).id if n.getContextByClass(stream.Voice) else None)==
                (voice.id if voice else None)]
            _require(following,'source tie has no following event')
            stop=following[0]
            _require(stop.isNote and stop.tie is not None and stop.tie.type in ('stop','continue') and
                _fraction(stop.getOffsetInHierarchy(score))==_fraction(start.getOffsetInHierarchy(score))+_fraction(start.duration.quarterLength),
                'source tie has no adjacent stop')
            if start.pitch==stop.pitch:continue
            _require(policy=='abc-legacy-slurs','source tie joins different pitches; select the documented ABC legacy-slur policy')
            corrections.append(dict(part=str(part.id),start_quarters=str(_fraction(start.getOffsetInHierarchy(score))),
                stop_quarters=str(_fraction(stop.getOffsetInHierarchy(score))),
                pitches=[start.pitch.nameWithOctave,stop.pitch.nameWithOctave],
                original_ties=[start.tie.type,stop.tie.type],selected='slur',
                reason='Legacy ABC hyphens join different pitches; preserve separate attacks and express legato as a slur',
                reference='https://abcnotation.com/wiki/abc:standard:v2.1#ties_and_slurs'))
            start.tie=tie.Tie('stop') if start.tie.type=='continue' else None
            stop.tie=tie.Tie('start') if stop.tie.type=='continue' else None
            score.insert(0,spanner.Slur(start,stop))
    return corrections


def _tuplet_notation(score):
    corrections=[]
    for event in score.recurse().notesAndRests:
        old=event.duration
        if not old.tuplets or old.isGrace:continue
        _require(len(old.tuplets)==1,'nested symbolic tuplets require explicit normalization')
        t=old.tuplets[0]
        ratio=F(t.numberNotesNormal,t.numberNotesActual)
        written=sum(_fraction(c.quarterLength) for c in old.components)
        if written*ratio==_fraction(old.quarterLength):continue
        # music21's Humdrum parser can put a note's augmentation dot into
        # durationNormal only. Express the same time using a dotted note and
        # the common actual/normal ratio, so MusicXML consumers agree.
        replacement=duration.Duration(_fraction(old.quarterLength)/ratio)
        _require(len(replacement.components)==1 and not replacement.tuplets,
            'symbolic tuplet needs a compound written duration')
        normalized=deepcopy(t)
        normalized.frozen=False
        unit=duration.Duration(type=replacement.type).components[0]
        normalized.durationActual=unit
        normalized.durationNormal=unit
        normalized.frozen=True
        replacement.appendTuplet(normalized)
        _require(_fraction(replacement.quarterLength)==_fraction(old.quarterLength),'tuplet normalization changed source duration')
        corrections.append(dict(at_quarters=str(_fraction(event.getOffsetInHierarchy(score))),
            duration_quarters=str(_fraction(old.quarterLength)),original_type=old.type,original_dots=old.dots,
            selected_type=replacement.type,selected_dots=replacement.dots,
            actual_notes=t.numberNotesActual,normal_notes=t.numberNotesNormal,
            reason='Preserve the parsed duration and express augmentation on the written note instead of only the normal tuplet unit'))
        event.duration=replacement
    if corrections:
        for part in score.parts:
            _require(not part.recurse().getElementsByClass(stream.Voice),
                'dotted-tuplet regrouping across multiple voices needs explicit voice streams')
            stream.makeNotation.makeTupletBrackets(part.flatten(),inPlace=True)
    return corrections


def _mei_lyrics(score,contents):
    """Restore literal source syllables; retain word position as metadata."""
    ns={'m':'http://www.music-encoding.org/ns/mei'}
    root=etree.fromstring(contents,etree.XMLParser(resolve_entities=False,no_network=True))
    sources={e.get('{http://www.w3.org/XML/1998/namespace}id'):e for e in root.findall('.//m:note',ns)+root.findall('.//m:chord',ns)}
    corrections=[]
    for event in score.recurse().notes:
        if not event.lyrics:continue
        source=sources.get(str(event.id))
        _require(source is not None,'MEI lyric needs a stable source note identifier')
        syllables=source.findall('m:verse/m:syl',ns)+source.findall('m:syl',ns)
        _require(len(syllables)==len(event.lyrics),'MEI composite lyric needs explicit syllable mapping')
        for lyric,syl in zip(event.lyrics,syllables,strict=True):
            _require(syl.get('con') in (None,'d','u'),'MEI elision needs explicit MusicXML lyric representation')
            text=''.join(syl.itertext())
            if lyric.text!=text:
                corrections.append(dict(source_id=str(event.id),verse=str(lyric.number),
                    parser_text=lyric.text,source_text=text,syllabic=lyric.syllabic,
                    reason='Preserve literal MEI syllable; MusicXML syllabic metadata already carries the word position'))
                lyric.text=text
    return corrections


def normalize(source,output,*,format,number=None,tie_policy='strict',pitch_policy='written'):
    source,output=Path(source),Path(output)
    _require(not output.exists(),'normalization output must be new')
    _require(format in ('abc','humdrum','musedata','mei'),'unsupported symbolic normalization format')
    _require(format!='abc' or type(number) is int,'ABC normalization requires an explicit tune number')
    _require(format=='abc' or number is None,'tune number applies only to ABC')
    _require(tie_policy=='strict' or (format=='abc' and tie_policy=='abc-legacy-slurs'),'invalid symbolic tie policy')
    _require(pitch_policy in ('written','concert'),'invalid symbolic pitch policy')
    original=source.read_bytes()
    selection={'number':number} if number is not None else {}
    score=converter.parse(source,format=format,forceSource=True,**selection)
    _require(isinstance(score,stream.Score) and len(score.parts)>0,'selection must resolve to one score with parts')
    _require(not any(isinstance(p,stream.PartStaff) for p in score.parts),
        'linked PartStaff normalization requires an explicit staff-to-part map')
    pitch_mappings=[]
    if pitch_policy=='concert':
        def pitched():
            return [n for e in score.recurse().notes for n in (e.notes if e.isChord else [e])]
        def identity(n):return [n.pitch.step,str(_fraction(n.pitch.alter)),n.pitch.octave]
        before=[(n.id,identity(n)) for n in pitched()]
        score.toSoundingPitch(inPlace=True)
        after=pitched()
        _require(len(before)==len(after) and all(i==n.id for (i,_),n in zip(before,after,strict=True)),
            'concert normalization changed source note identity')
        pitch_mappings=[dict(source_id=str(i),written=p,concert=identity(n))
            for (i,p),n in zip(before,after,strict=True) if p!=identity(n)]
        # The exporter normally returns sounding scores to written instrument
        # pitch. This selected output is explicitly concert notation instead.
        for inst in score.recurse().getElementsByClass(instrument.Instrument):inst.transposition=None
    corrections=_legacy_ties(score,tie_policy) if format=='abc' else []
    tuplet_corrections=_tuplet_notation(score)
    lyric_corrections=_mei_lyrics(score,original) if format=='mei' else []
    notes,parts=[],[]
    for ordinal,part in enumerate(score.parts,1):
        target=f'P{ordinal}'
        parts.append(dict(source_id=str(part.id),normalized_id=target,name=part.partName))
        part.id=target
        instruments=list(part.recurse().getElementsByClass(instrument.Instrument))
        if not instruments:
            value=instrument.Instrument();part.insert(0,value);instruments=[value]
        for value in instruments:value.partId=target
        measures={id(m):i for i,m in enumerate(part.getElementsByClass(stream.Measure),1)}
        for event in part.recurse().notesAndRests:
            _require(event.isRest or event.isNote or event.isChord,'unpitched normalization needs explicit percussion identity')
            voice=event.getContextByClass(stream.Voice)
            measure=event.getContextByClass(stream.Measure)
            _require(measure is not None and id(measure) in measures,'source event needs a measure identity')
            members=event.notes if event.isChord else [event]
            for member_index,n in enumerate(members):
                identity=f'{target}-source-note-{len(notes)+1}'
                source_id=n.id if isinstance(n.id,str) else None
                # Original file bytes retain original IDs; these local join IDs
                # distinguish even unisons with identical onsets and durations.
                n.id=identity
                ties=[] if n.tie is None else (['start','stop'] if n.tie.type=='continue' else [n.tie.type])
                lyrics=[]
                if member_index==0:
                    for lyric in event.lyrics:
                        _require(not lyric.isComposite,'composite source lyrics require explicit elision preservation')
                        lyrics.append(dict(number=str(lyric.number),text=lyric.text,syllabic=lyric.syllabic))
                notes.append(dict(id=identity,source_id=source_id,part=target,voice=str(voice.id) if voice is not None else 'implicit',
                    measure=measures[id(measure)],at=str(_fraction(event.getOffsetInHierarchy(score))),
                    duration=str(_fraction(event.duration.quarterLength)),
                    pitch=None if n.isRest else [n.pitch.step,str(_fraction(n.pitch.alter)),n.pitch.octave],
                    ties=sorted(ties),grace=event.duration.isGrace,lyrics=lyrics))
    proof=dict(schema='melopresto.symbolic-normalization.v1',source_sha256=hashlib.sha256(original).hexdigest(),
        source_format=format,selection=selection,tie_policy=tie_policy,tie_corrections=corrections,
        tuplet_corrections=tuplet_corrections,
        lyric_corrections=lyric_corrections,
        pitch_policy=pitch_policy,pitch_mappings=pitch_mappings,
        engine='unchanged music21 parser and MusicXML writer',
        version=music21.__version__,make_notation=False,parts=parts,notes=notes,
        duration_quarters=str(_fraction(score.duration.quarterLength)),
        matched_pitched_segments=sum(n['pitch'] is not None for n in notes),
        matched_rest_segments=sum(n['pitch'] is None for n in notes),
        matched_lyrics=sum(len(n['lyrics']) for n in notes),voice_count=len({(n['part'],n['voice']) for n in notes}),
        coverage='Exact parsed notes/rests, written pitch, timing, ties, grace, voice/part grouping and lyrics. Original artifact retains editorial/source metadata; no universal source-token preservation claim.')
    with TemporaryDirectory(prefix='melo-symbolic-normalize-') as temporary:
        pending=Path(temporary)/'score.musicxml'
        _write(score,pending)
        contents=pending.read_bytes()
        verify_score(contents,proof)
        _require(source.read_bytes()==original,'source changed during normalization')
        proof['musicxml_sha256']=hashlib.sha256(contents).hexdigest()
        output.write_bytes(contents)
    return proof
