"""Consolidate append-only evidence without interpreting or truncating narration.

Only transport state lives here. Full capture/UIA/drawing data remains local.
"""
import copy

NO_TREE = 'Temporary visual buffer; no accessibility tree scan'


def clean(value):
    return {k:copy.deepcopy(v) for k,v in value.items() if v is not None and v not in ('',[],{})}


def source_frames(source):
    return list(dict.fromkeys(([source['frame_id']] if source.get('frame_id') else [])
                              +source.get('frame_ids',[])+source.get('visual_frames',[])))


def consolidate(wire, state, known_items=()):
    """Append frame-field deltas and new edges; never rewrite earlier messages."""
    if wire.get('mode') != 'reply':
        return copy.deepcopy(wire)
    known_frames=state.setdefault('frames',{})
    known_edges=state.setdefault('edges',{})
    known_sources=state.setdefault('sources',[])
    result={k:copy.deepcopy(wire[k]) for k in (
        'mode','current_turn_note_ids','new_sources','attached_frame_ids','allow_visual_requests',
        'interaction_context','visual_followup','flush_reason') if k in wire}
    frames={}
    def put(fid, fields):
        frames.setdefault(fid,{'id':fid}).update(copy.deepcopy(fields))

    for frame in wire.get('new_screens',[]):
        put(frame['id'],{k:v for k,v in frame.items() if k!='id'})
    for finding in wire.get('new_visual_findings',[]):
        fields={k:finding[k] for k in ('analysis','error') if k in finding}
        if 'analysis' in fields:fields['error']=None
        elif 'error' in fields:fields['analysis']=None
        put(finding['frame_id'],fields)
    for source in wire.get('new_sources',[]):
        if source['id'] not in known_sources:known_sources.append(source['id'])
        known_edges[source['id']]=list(dict.fromkeys(known_edges.get(source['id'],[])+source_frames(source)))
    before_edges=copy.deepcopy(known_edges)
    def link(source, frame):
        edges=known_edges.setdefault(source,[])
        if frame not in edges:edges.append(frame)
    for turn in wire.get('visual_timeline',[]):
        for shot in turn.get('screenshots',[]):
            link(turn['note_id'],shot['frame_id'])
            put(shot['frame_id'],{k:shot[k] for k in ('at_ms','observed_until_ms') if k in shot})

    pointing=[]
    grounding=wire.get('grounding') or {}
    for frame in grounding.get('frames',[]):
        fid=frame['frame_id']
        put(fid,{k:frame[k] for k in ('at_ms','window') if k in frame})
        for speech in frame.get('speech',[]):link(speech['note_id'],fid)
        cursors=[h for h in frame.get('spatial_hints',[]) if h.get('source')=='sampled_cursor']
        has_candidates=False
        for hint in frame.get('spatial_hints',[]):
            # A stored cursor-derived note anchor can be exactly the same evidence.
            # Distinct positions or competing candidate controls are never collapsed.
            if hint.get('source')=='note_anchor' and any(
                hint.get('point_normalized') is not None
                and hint.get('point_normalized')==c.get('point_normalized')
                and hint.get('candidate_elements')==c.get('candidate_elements') for c in cursors):
                continue
            row=clean({k:v for k,v in hint.items() if k!='meaning'})
            if row.get('candidate_elements'):
                row['candidate_elements']=[clean(e) for e in row['candidate_elements']]
                has_candidates=True
            pointing.append(dict(frame_id=fid,**row))
        status=frame.get('accessibility_status')
        if status and (has_candidates or status!=NO_TREE):
            put(fid,{'accessibility_status':status})
    links=[dict(note_id=source,frame_ids=[f for f in edges if f not in before_edges.get(source,[])])
           for source,edges in known_edges.items() if any(f not in before_edges.get(source,[]) for f in edges)]
    if links:result['frame_links']=links
    updates=[]
    for fid, frame in frames.items():
        old=known_frames.get(fid,{})
        changed={k:v for k,v in frame.items() if k=='id' or k not in old or old[k]!=v}
        if len(changed)>1:updates.append(changed)
        known_frames.setdefault(fid,{}).update(frame)
    if updates:result['frames']=updates
    if pointing:result['pointing']=pointing
    opened=grounding.get('opened_item')
    if opened:
        known=set(known_sources)|set(known_items)
        # An unseen focused item needs its text once, rather than an unresolved ID.
        result['opened_item']=(clean({k:opened[k] for k in ('note_id','frame_id') if k in opened})
                               if opened.get('note_id') in known else clean(opened))
    recent=list(dict.fromkeys(i for turn in wire.get('recent_speech',[]) for i in turn['note_ids']))
    if recent:result['recent_source_ids']=recent
    attachments=[clean({k:v[k] for k in ('frame_id','annotated') if k in v}) for v in wire.get('visual_evidence',[])]
    if attachments:result['attachments']=attachments
    return result
