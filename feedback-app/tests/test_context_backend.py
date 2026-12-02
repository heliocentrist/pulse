from PIL import Image
import visual_context

def test_visual_observer_keeps_the_selected_codex_connection_and_unknown_usd(tmp_path):
    Image.new('RGB',(640,480),'white').save(tmp_path/'f.png')
    req=dict(mode='reply',current_turn_note_ids=['u'],current_turn_stroke_ids=[],
        session=dict(notes=[dict(id='u',author='You',text='Make this clearer',frame_id='f')],strokes=[],transcript=[],
                     captures=[dict(id='f',image='f.png',at_ms=1,size=[640,480])]),
        visual_evidence=[dict(frame_id='f',image='f.png',annotated=False)])
    cfg=dict(backend='codex',model='gpt-fixture-organizer',visual_model='gpt-fixture-vision',
        providers=['local-codex'],visual_providers=['local-codex'],zdr=True,codex_profile_version='test-policy')
    def call(req,images,instructions,schema,**kwargs):
        assert kwargs['config']['backend']=='codex'
        if req['mode']=='vision':
            assert kwargs['config']['codex_profile_version']=='test-policy'
            return dict(scene='A page',elements=[],annotations=[],uncertain=False,metrics=dict(usage=dict(cost=None)))
        return dict(visual_requests=[],metrics=dict(usage=dict(cost=None)))
    value=visual_context.run(req,tmp_path,'',{},cfg,lambda _:None,call)
    assert value['visual_routing']['cost'] is None
