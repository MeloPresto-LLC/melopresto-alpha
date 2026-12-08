# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Complete operational analysis of ordinary notation using unchanged music21.

The profile ensemble proposes keys; explicit source modes take precedence.
Every nomination receives a stored operational decision. No profile consensus
or new scalar notion of tonal distance is a prerequisite for conversion.
"""
from collections import Counter
from fractions import Fraction as F
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from lxml import etree
from music21 import chord, key, note, pitch, roman, stream

from .analysis import MODE_ROTATIONS, PROFILE_ANALYZERS, _ensemble, _stock_pitch
from .analysis_ready import build_event_package
from .mt_adjudication import TransitionDecision
from .preanalyzed_satb import _parse_source, roman_function_claim
from .ready_package import _require
from .ready_time import SoundingNotes, index_musicxml


POLICY = dict(name='music21-symbolic-ensemble-v3', window_measures=4,
    inferred_modulation_minimum_agreement=0.75, inferred_modulation_minimum_margin=0.10,
    inferred_modulation_minimum_windows=2,
    opening_tie_break='profile vote count then declared analyzer order',
    weak_change='retain preceding operational key while recording the nomination',
    explicit_source_mode='adopt declared diatonic signature and mode',
    signature_without_mode='retain written signature as evidence; infer tonic and mode from pitches, including historical incomplete signatures',
    inferred_key_spelling='After profile voting, select the enharmonic key spelling with greatest duration-weighted agreement with written scale members; then written tonic, preceding spelling and original proposal break ties. Raw profile spellings remain evidence.',
    harmony='music21 root and Roman function from exact sounding slices; preserve written spellings; fewer than three written note classes select no chord label')


def _pitch(value):
    p=pitch.Pitch()
    p.step,p.octave=value['step'],int(value['octave'])
    p.accidental=pitch.Accidental(float(F(value['alter'])))
    return p


def _region(tonal_key, at):
    mode=tonal_key.mode
    _require(mode in MODE_ROTATIONS, 'selected key mode has no supported diatonic configuration')
    return dict(offset=at*4,tonic=_stock_pitch(tonal_key.tonic,octave=4),
        conventional_tonic=tonal_key.tonic.name,mode=mode,
        mode_rotation=MODE_ROTATIONS[mode][0],melo_mode=MODE_ROTATIONS[mode][1])


def _identity(region):
    return region['conventional_tonic'],region['mode_rotation']


def _declarations(root, exact):
    """Use the same exact note/measure identities as the common source index."""
    declarations={}
    measures={(m.part,m.ordinal):m for m in exact.measures}
    notes={(n.part,n.measure,n.order):n for n in exact.notes}
    for part in root.findall('part'):
        divisions=None
        for ordinal,measure in enumerate(part.findall('measure'),1):
            start=measures[part.get('id'),ordinal].at
            cursor=start
            order=0
            for element in measure:
                if element.tag=='attributes':
                    if element.find('divisions') is not None:divisions=int(element.findtext('divisions'))
                    _require(element.find('transpose') is None,
                        'transposing parts require a declared concert-pitch analysis mapping')
                    for signature in element.findall('key'):
                        _require(signature.find('fifths') is not None,'nontraditional key signature requires an explicit scale profile')
                        value=(int(signature.findtext('fifths')),signature.findtext('mode'))
                        _require(value[1] is None or value[1] in MODE_ROTATIONS,'source mode requires a supported diatonic profile')
                        previous=declarations.get(cursor)
                        claims=[*(previous[2] if previous else []),
                            dict(part=part.get('id'),staff=signature.get('number'),fifths=value[0],mode=value[1])]
                        explicit={(c['fifths'],c['mode']) for c in claims if c['mode'] is not None}
                        _require(len(explicit)<=1,
                            'conflicting simultaneous key declarations require a polytonal analysis contract')
                        selected=next(iter(explicit)) if explicit else (claims[0]['fifths'],None)
                        declarations[cursor]=(*selected,claims)
                elif element.tag=='note':
                    order+=1
                    n=notes[part.get('id'),ordinal,order]
                    if not n.chord:cursor=n.at+n.duration
                elif element.tag in ('forward','backup'):
                    cursor+=F(int(element.findtext('duration')),4*divisions)*(-1 if element.tag=='backup' else 1)
    return declarations


def _window(notes, start, stop):
    result=stream.Stream()
    for n in notes:
        left,right=max(n.at,start),min(n.at+n.duration,stop)
        if n.kind=='pitch' and left<right:
            value=note.Note(_pitch(n.pitch));value.duration.quarterLength=(right-left)*4
            result.insert((left-start)*4,value)
    return result


def _profile_spelling(selected, window, current):
    """Profiles measure pitch classes; source spelling chooses the lattice path."""
    observed=[(n.pitch,F(n.duration.quarterLength)) for n in window.recurse().notes]
    tonics=[selected.tonic,*selected.tonic.getAllCommonEnharmonics(),
            *(p for p,_ in observed if p.pitchClass==selected.tonic.pitchClass)]
    candidates=[]
    for tonic in tonics:
        if tonic.name in [k.tonic.name for k in candidates]:continue
        candidates.append(key.Key(tonic.name,selected.mode))
    def spelling(p):return p.step,F(p.alter)
    scores=[]
    for candidate in candidates:
        scale={spelling(p) for p in candidate.pitches}
        scores.append(dict(tonic=candidate.tonic.name,mode=candidate.mode,
            matching_scale_duration=str(sum((duration for p,duration in observed if spelling(p) in scale),F(0))),
            matching_tonic_duration=str(sum((duration for p,duration in observed if spelling(p)==spelling(candidate.tonic)),F(0)))))
    winner=max(range(len(candidates)),key=lambda i:(F(scores[i]['matching_scale_duration']),
        F(scores[i]['matching_tonic_duration']),current is not None and candidates[i].tonic.name==current.tonic.name,-i))
    return candidates[winner],dict(raw_selected_tonic=selected.tonic.name,
        selected_tonic=candidates[winner].tonic.name,candidates=scores,policy=POLICY['inferred_key_spelling'])


def _choose(profiles, signature, current=None, window=None):
    """Complete the choice even when profilers disagree; preserve the votes."""
    if signature is not None and signature[1] is not None:
        selected=key.KeySignature(signature[0]).asKey(mode=signature[1])
        return selected,'adopt explicitly declared signature and mode'
    eligible=[]
    for result in profiles['algorithms']:
        if 'tonic' not in result:continue
        candidate=key.Key(result['tonic'],result['mode'])
        eligible.append(candidate)
    if eligible:
        votes=Counter((k.tonic.name,k.mode) for k in eligible)
        winner=max(votes,key=lambda value:(votes[value],-next(i for i,k in enumerate(eligible) if (k.tonic.name,k.mode)==value)))
        selected=key.Key(*winner)
        reason='select profile plurality; ties follow recorded analyzer order'
        if window is not None:
            selected,evidence=_profile_spelling(selected,window,current)
            profiles['spelling_selection']=evidence
            reason+='; choose key spelling from duration-weighted written scale evidence'
        return selected,reason
    if current is not None:
        return current,'retain preceding operational key when the window supplies no eligible profile'
    raise ValueError('source has no pitched evidence for an opening key')


def _profiles(window):
    from music21.analysis import discrete
    result=_ensemble(window)
    # Retain all competing readings rather than silently making a printed
    # signature without a mode an implicit major-key declaration.
    for row,name in zip(result['algorithms'],PROFILE_ANALYZERS,strict=True):
        if 'error' in row:continue
        solution=getattr(discrete,name)().getSolution(window)
        row['alternatives']=[dict(tonic=k.tonic.name,mode=k.mode,correlation=k.correlationCoefficient)
            for k in (solution,*solution.alternateInterpretations)]
    return result


def analyze(source, *, work_id):
    tree,_,_=_parse_source(Path(source))
    root=tree.getroot()
    _require(not any(isinstance(e.tag,str) and e.tag.startswith('{urn:melopresto:') for e in root.iter()),
        'symbolic inference requires standard source notation, not previously selected MeloPresto facts')
    exact=index_musicxml(etree.tostring(root))
    declarations=_declarations(root,exact)
    first_part=root.find('part').get('id')
    measures=[m for m in exact.measures if m.part==first_part]
    boundaries=sorted({F(0),*(m.at for m in measures),*declarations})
    windows=[]
    current=None
    window_notes=SoundingNotes(exact.notes)
    for at in boundaries:
        if at>=exact.duration:continue
        index=max(i for i,m in enumerate(measures) if m.at<=at)
        last=measures[min(index+POLICY['window_measures']-1,len(measures)-1)]
        stop=last.at+last.duration
        window=_window(window_notes(at,stop),at,stop)
        profiles=_profiles(window)
        # Only a declaration at this location constrains a new nomination.
        # An earlier signature remains source evidence, not a prohibition on
        # recognizing a later modulation without a printed signature change.
        signature=declarations.get(at)
        selected,reason=_choose(profiles,signature,current,window)
        region=_region(selected,at)
        windows.append(dict(at_quarters=str(at*4),end_quarters=str(stop*4),profiles=profiles,
            declaration=signature,region=region,selection=dict(selected_tonic=selected.tonic.name,
                selected_mode=selected.mode,reason=reason)))
        current=selected
    _require(windows,'source has no analytical windows')
    runs=[]
    for window in windows:
        if not runs or window['declaration'] is not None or _identity(runs[-1][0]['region'])!=_identity(window['region']):runs.append([])
        runs[-1].append(window)
    candidates=[run[0]['region'] for run in runs]
    decisions=[]
    operational=[candidates[0]]
    for ordinal,run in enumerate(runs[1:],1):
        explicit=any(w['declaration'] is not None and w['declaration'][1] is not None for w in run)
        strong=any(w['profiles']['agreement']>=POLICY['inferred_modulation_minimum_agreement'] and
            (w['profiles']['median_margin'] or 0)>=POLICY['inferred_modulation_minimum_margin'] for w in run)
        adopt=explicit or (strong and len(run)>=POLICY['inferred_modulation_minimum_windows'])
        reason='adopt explicit source mode' if explicit else ('adopt sustained agreeing profile run' if adopt else 'retain operational key; preserve weak or brief candidate run')
        decisions.append(TransitionDecision(f'{work_id}:transition:{ordinal:03d}',
            'modulation' if adopt else 'tonicization',reason_codes=(reason,),
            confidence=max(w['profiles']['agreement'] for w in run)))
        for w in run:w['selection'].update(operational_state_change=adopt,operational_reason=reason)
        if adopt:operational.append(run[0]['region'])
    times=sorted({F(0),exact.duration,*(n.at for n in exact.notes if n.duration>0),
        *(n.at+n.duration for n in exact.notes if n.duration>0),*(r['offset']/4 for r in operational)})
    events=[]
    event_notes=SoundingNotes(exact.notes)
    for at,stop in zip(times,times[1:]):
        region=next(r for r in reversed(operational) if r['offset']<=at*4)
        sounding=event_notes(at,stop)
        evidence=dict(observed_note_ids=[n.id for n in sounding],selected_start_quarters=str(at*4),selected_end_quarters=str(stop*4),
            policy='Adopt sounding written pitches; music21 supplies conventional root and function')
        event=dict(region,offset=at*4,duration=(stop-at)*4,analysis_measure_start=at*4,
            kind='no-chord',figure='silent source interval',root=None,declared_bass=None,
            declared_pitches=(),selected_function=None,source_row=evidence,
            decision_reason='Adopt the recorded symbolic inference policy and exact source-note evidence')
        distinct_classes={(n.pitch['step'],F(n.pitch['alter'])) for n in sounding}
        evidence['observed_written_pitches']=[n.pitch for n in sounding]
        if sounding and len(distinct_classes)<3:
            event['figure']='monophonic or dyadic source slice: select no chord label'
            evidence['operational_reason']='Insufficient simultaneous chord members; select no chord label and retain all sounding notes'
        if len(distinct_classes)>=3:
            harmony=chord.Chord([_pitch(n.pitch) for n in sounding])
            harmonic_root=harmony.root()
            numeral=roman.romanNumeralFromChord(harmony,key.Key(region['conventional_tonic'],region['mode']))
            event.pop('selected_function')
            event.update(kind='chord',figure=numeral.figure,root=_stock_pitch(harmonic_root,octave=4),
                declared_bass=_stock_pitch(harmony.bass(),octave=4),
                declared_pitches=tuple(_stock_pitch(p,octave=4) for p in harmony.pitches),
                function_claim=roman_function_claim(numeral))
            evidence.update(selected_root=harmonic_root.name,selected_roman=numeral.figure)
        events.append(event)
    return events,candidates,decisions,dict(policy=POLICY,windows=windows,
        source_note_count=sum(n.kind=='pitch' for n in exact.notes),
        source_duration_quarters=str(exact.duration*4),
        limitation='Profile inference supports major/minor; explicit source modes support all diatonic modes. Sounding-slice harmonies include ornaments; no separate non-chord-tone classifier is claimed.')


def build_package(source,directory,*,work_id,melody_part,policy_version,melody_staff=None,melody_voice=None,
                  additional_resources=(),normalization=None,empty_span_ranges=None):
    source=Path(source)
    events,regions,decisions,proof=analyze(source,work_id=work_id)
    with TemporaryDirectory(prefix='melo-symbolic-analysis-') as temporary:
        evidence=Path(temporary)/'inferred-analysis.json'
        evidence.write_text(json.dumps(proof,indent=2,default=str)+'\n')
        return build_event_package(source,evidence,directory,events,work_id=work_id,
            melody_part=melody_part,melody_staff=melody_staff,melody_voice=melody_voice,
            policy_version=policy_version,reader='music21-symbolic-ensemble',reader_version='3',
            state_events=regions,adjudication_decisions=decisions,adjudication_mode='adjudicated',
            retain_repeated_candidates=True,
            empty_span_ranges=empty_span_ranges,
            alignment=dict(source_clock='exact written MusicXML coordinates',inference_policy=POLICY),
            source_preparation=dict(analysis=proof,normalization=normalization),
            additional_resources=[dict(id='original-standard-score',role='source-evidence',path=source),*additional_resources])
