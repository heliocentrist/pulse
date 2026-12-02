import copy
import pytest
import organizer as o


def request():
    return dict(mode='reply',current_turn_note_ids=['u'],known_frame_ids=['f'],session=dict(notes=[
        dict(id='u',author='You',kind='Idea',at_ms=10,text='Actually, use orange. Make the image sharper.',history=[]),
        dict(id='q',author='Agent',kind='Question',text='Blue or orange?',question_type='choice',resolved=False,updated_at_ms=4),
        dict(id='i',author='Agent',kind='Change',text='Sharpen the image',updated_at_ms=5)],captures=[]))


def result(**kwargs):
    return dict(operations=[],question_answers=[],intervention='none',message='',**kwargs)


def quote(text='use orange.'):
    return [dict(note_id='u',quote=text)]


def operation(action='update',id='i'):
    return dict(action=action,item_id=id,kind='Change',text='Improve image clarity',subject='hero image',
                evidence=quote('Make the image sharper.'),frame_ids=['f'],frame_id='f',point=None,question_type='none')


def test_quotes_have_exact_unicode_offsets_and_canonical_text():
    notes={'u':dict(id='u',author='You',text='🙂  I’d choose ORANGE.\nPlease.')}
    e=o.evidence([dict(note_id='u',quote="i'd choose orange.")],notes)[0]
    assert notes['u']['text'][e['start']:e['end']]==e['quote']=='I’d choose ORANGE.'


@pytest.mark.parametrize('entries,allowed',[(quote('use blue'),None),(quote(),set()),([dict(note_id='i',quote='Sharpen')],None)])
def test_fabricated_agent_and_stale_quotes_are_rejected(entries,allowed):
    with pytest.raises(ValueError): o.evidence(entries,{n['id']:n for n in request()['session']['notes']},allowed)


def test_raw_speech_has_no_invented_classification_and_history_is_local():
    req=request();original=copy.deepcopy(req);prepared=o.prepare(req)
    assert 'kind' not in prepared['session']['notes'][0]
    assert 'history' not in prepared['session']['notes'][0]
    assert len(prepared['organizer_context']['items'])==2
    assert original==req


def test_cleanup_uses_only_sources_and_ledger_without_a_duplicate_timeline():
    req=request();req['visual_timeline']=[{'unrelated':'large timeline'}]
    req['session']['transcript']=[{'text':'repeat'}]
    req['session']['notes'][2]['kind']='Observation'
    compact=o.reconciliation_request(o.prepare(req))
    assert compact['organizer_context']['items'][1]['kind']=='Evaluation'
    assert 'transcript' not in compact['session'] and 'visual_timeline' not in compact
    assert all(n['author']=='You' for n in compact['session']['notes'])


def test_final_report_uses_organizer_route_without_unrequested_images(tmp_path,monkeypatch):
    import json
    import agent
    from test_final_report import response, report
    req=request();req.update(mode='summary',visual_evidence=[])
    path=tmp_path/'request.json';path.write_text(json.dumps(req),encoding='utf-8')
    config=dict(model='interactive',providers=['private'],organizer_model='organizer',organizer_providers=['private'],zdr=True)
    seen=[]
    def remote(request,images,instructions,schema,**kwargs):
        seen.append((request,images,kwargs))
        return response(report())
    monkeypatch.setattr(agent,'options',lambda:config)
    monkeypatch.setattr(agent,'run_remote',remote)
    value=agent.run(path)
    assert value['final_report'] and value['observations']==[]
    assert len(seen)==1
    body,images,args=seen[0]
    assert images==[] and body['mode']=='final_report'
    assert args['config']['model']=='organizer' and args['config']['providers']==['private'] and args['config']['zdr']


def test_update_and_attach_keep_identity_and_version():
    req=request();v=result();v['operations']=[operation()]
    n=o.compile_result(v,req)['observations'][0]
    assert n['item_id']=='i' and n['expected_updated_at_ms']==5 and n['source_note_ids']==['u']
    v['operations']=[operation('attach')];v['operations'][0]['text']=''
    assert o.compile_result(v,req)['observations'][0]['text']=='Sharpen the image'
    v['operations']=[operation('update','missing')]
    with pytest.raises(ValueError): o.compile_result(v,req)


def test_background_evidence_does_not_block_current_refinements_or_repeat_old_items():
    req=request();req['session']['notes'].append(dict(id='old',author='You',text='Bigger image'))
    v=result();op=operation();op['evidence']+= [dict(note_id='old',quote='Bigger image')];v['operations']=[op]
    n=o.compile_result(v,req)['observations'][0]
    assert n['source_note_ids']==['u']
    op['evidence']=[dict(note_id='old',quote='Bigger image')]
    assert o.compile_result(v,req)['observations']==[]


def test_choice_is_atomic_and_reuses_reopened_decision():
    req=request();v=result();a=dict(question_id='q',answer='Orange',resolved=True,evidence=quote(),intent='choice',decision_text='Use orange',decision_item_id=None)
    v['question_answers']=[a]
    compiled=o.compile_result(v,req)
    assert compiled['observations']==[] and compiled['question_answers'][0]['decision']['text']=='Use orange'
    duplicate=operation('create',None);duplicate.update(kind='Decision',text='Choose orange',evidence=quote())
    v['operations']=[duplicate]
    assert o.compile_result(v,req)['observations']==[]
    v['operations']=[]
    req['session']['notes'][1]['decision_item_id']='d'
    req['session']['notes'].append(dict(id='d',author='Agent',kind='Decision',text='Use blue',archived=True))
    prepared=o.prepare(req)
    assert any(n['id']=='d' for n in prepared['session']['notes'])
    a['resolved']=False
    assert o.compile_result(v,prepared)['question_answers'][0]['decision']==dict(item_id='d',text='Use orange',subject='',reopen=True,expected_updated_at_ms=0)
    a['intent']='answer';req['session']['notes'][1]['question_type']='fact'
    assert o.compile_result(v,req)['question_answers'][0]['decision'] is None
    a['intent']='context'
    assert o.compile_result(v,req)['question_answers']==[]


def test_correcting_a_question_premise_closes_it_without_inventing_a_choice():
    req=request();req['session']['notes'][0]['text']='Neither; I meant the article heading.'
    v=result();v['question_answers']=[dict(question_id='q',answer='The article heading, not the navigation.',
        resolved=True,intent='correction',decision_item_id=None,decision_text=None,
        evidence=quote('Neither; I meant the article heading.'))]
    answer=o.compile_result(v,req)['question_answers'][0]
    assert answer['resolved'] and answer['decision'] is None
    assert answer['question_id']=='q' and answer['source_note_ids']==['u']


def test_redundant_promoted_change_cannot_become_an_invalid_linked_decision():
    req=request();v=result();v['question_answers']=[dict(question_id='q',answer='Orange',resolved=True,
        evidence=quote(),intent='choice',decision_text='Use orange',decision_item_id=None)]
    promoted=operation('update','i');promoted.update(kind='Decision',text='Use orange',evidence=quote())
    v['operations']=[promoted]
    compiled=o.compile_result(v,req)
    assert compiled['question_answers'][0]['decision']['item_id'] is None
    assert compiled['observations']==[]


def test_live_visual_route_honors_configured_organizer(tmp_path,monkeypatch):
    import json, agent, visual_context
    path=tmp_path/'request.json';path.write_text(json.dumps(dict(request(),visual_evidence=[])),encoding='utf-8')
    seen=[]
    def pipeline(req,folder,instructions,schema,config,event,call):
        seen.append(config);return {'visual_routing':{}}
    monkeypatch.setattr(visual_context,'run',pipeline)
    agent.run(path,config=dict(model='legacy',providers=['legacy-provider'],organizer_model='strong',
        organizer_providers=['google-vertex'],zdr=True,visual_pipeline=True))
    assert seen[0]['model']=='strong' and seen[0]['providers']==['google-vertex']
    assert seen[0]['reasoning']=={'effort':'low'} and seen[0]['zdr']


def test_periodic_organizer_cannot_overwrite_fast_question_ledger(tmp_path,monkeypatch):
    import json,agent
    req=dict(request(),visual_evidence=[],conversation_owner='fast')
    path=tmp_path/'request.json';path.write_text(json.dumps(req),encoding='utf-8')
    seen=[]
    def remote(req,images,instructions,schema,**kwargs):
        seen.append(instructions)
        value=result();value['intervention']='question';value['message']='Duplicate question?'
        value['question_answers']=[{'question_id':'q','answer':'Wrong'}]
        op=operation('update','q');op.update(kind='Question',text='Wrong new question');value['operations']=[op]
        return value
    monkeypatch.setattr(agent,'run_remote',remote)
    value=agent.run(path,config=dict(model='test',providers=[],zdr=True,visual_pipeline=False))
    assert value['question_answers']==[] and value['observations']==[]
    assert value['message']=='' and value['intervention']=='none'


def cleanup():
    return dict(items=[dict(keep_id='i',merge_ids=[],kind='Change',text='Sharpen the image',subject='hero image',
                           evidence=quote('Make the image sharper.'),frame_ids=['f'])],retire=[])


def test_cleanup_accounts_for_every_item_and_protects_confirmed_work():
    req=request();v=cleanup()
    assert o.compile_reconciliation(dict(items=[],retire=[]),req)['reconciliation']==dict(groups=[],retire=[])
    compiled=o.compile_reconciliation(v,req)
    assert compiled['reconciliation']['groups'][0]['expected_versions']=={'i':5}
    v['retire']=[dict(item_id='i',reason='duplicate')]
    with pytest.raises(ValueError): o.compile_reconciliation(v,req)
    req['session']['notes'][2]['intent_confirmed']=True
    with pytest.raises(ValueError): o.compile_reconciliation(dict(items=[],retire=[dict(item_id='i',reason='context')]),req)
    v=cleanup();v['items'][0]['text']='An invented edit'
    with pytest.raises(ValueError): o.compile_reconciliation(v,req)


def test_cleanup_cannot_merge_or_rewrite_a_settled_question_choice():
    req=request();req['session']['notes'][1].update(resolved=True,decision_item_id='i')
    req['session']['notes'][2]['kind']='Decision'
    with pytest.raises(ValueError): o.compile_reconciliation(cleanup(),req)
    with pytest.raises(ValueError): o.compile_reconciliation(dict(items=[],retire=[dict(item_id='i',reason='context')]),req)
