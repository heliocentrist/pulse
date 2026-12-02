"""Optional guided-review intent contract; imported only by the prototype."""
from review_dialogue import obj,TEXT,SCHEMA

NAVIGATION = '''This is also a guided review. guided_review lists the ONLY prepared scenarios and changes you can show.
Recognize a fresh, direct spoken request to navigate NOW: next, back, repeat, stay, or show a named scenario/change.
Resolve names by meaning, including aliases such as "invitation flow". For show use an exact supplied scenario or
change ID; for relative actions use target_id=null. Cite the exact command span and its fresh note_id.
A short answer to an ACTUALLY ASKED destination clarification also requests navigation: after "invitations or
pricing?", "the invitation one" means show that destination now. Return BOTH its question answer and navigation.
Answer matching must not suppress this navigation action. Use change IDs for broad flows and script IDs for
specific prepared situations; the native app resolves broad flows using visit history.
Never interpret hypothetical UI behavior, quoted labels, descriptions of past navigation, or product feedback
as a command to you. "This button should go back to invitations" is feedback, not navigation. Negated or
withdrawn requests must not move the browser; use stay if a pending navigation is explicitly canceled.
Use the most recent completed intent. If the destination is ambiguous, navigation=null and ask one brief
clarification if permitted. Ordinary feedback remains ordinary feedback. Mixed feedback plus a command
can navigate; quote ONLY the command span so its accompanying feedback is preserved.
Navigation needs no new clarification question or answer acknowledgment. Return navigation=null otherwise.'''

def navigation_schema(guided):
    ids=list(dict.fromkeys(x['id'] for key in ('scenarios','changes') for x in guided.get(key,[])))
    nav=obj(dict(action={'type':'string','enum':['next','back','show','repeat','stay']},
        target_id={'anyOf':[{'type':'null'},{'type':'string','enum':ids}]},note_id=TEXT,quote=TEXT))
    return obj(dict(SCHEMA['properties'],navigation={'anyOf':[{'type':'null'},nav]}))

def navigation_patch(value,wire):
    nav=value.get('navigation')
    if nav is None:return None
    guided=wire.get('guided_review')or{}
    ids={x['id'] for key in ('scenarios','changes') for x in guided.get(key,[])}
    speech={s['id']:s['text']for s in wire['speech']if s['id']in wire['fresh_speech_ids']}
    action=nav.get('action');target=nav.get('target_id');quote=nav.get('quote','')
    if (not guided or action not in {'next','back','show','repeat','stay'}
        or (action=='show' and target not in ids) or (action!='show' and target is not None)
        or not quote.strip() or quote not in speech.get(nav.get('note_id'),'')
        or nav['note_id']in guided.get('handled_source_ids',[])):
        raise ValueError('Navigation lacks a scoped destination or fresh exact speech evidence')
    return dict(action=action,target_id=target,note_id=nav['note_id'],quote=quote)

