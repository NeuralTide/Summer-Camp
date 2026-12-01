//! Full planner/author coordinator exercised against a deterministic fake CLI.
#![cfg(unix)]
use camp_engine::Engine;
use camp_core::{BuildConfig,CourseLevel,CurationMode,CourseStatus};
#[tokio::test]
async fn planning_pauses_for_review_then_authors_and_can_resume(){
    let dir=tempfile::tempdir().unwrap();let script=dir.path().join("agent.py");
    std::fs::write(&script,r#"
import json,sys,urllib.request
config=json.loads(sys.argv[1])['mcpServers']['metaharness']['env']
def tool(name,args):
    body=json.dumps({'name':name,'arguments':args}).encode()
    req=urllib.request.Request(config['SUMMER_CAMP_RPC'],body,{'Content-Type':'application/json','Authorization':'Bearer '+config['SUMMER_CAMP_TOKEN']})
    with urllib.request.urlopen(req) as r: result=json.load(r)
    if result.get('isError'): raise RuntimeError(result)
    return json.loads(result['content'][0]['text'])
prompt=sys.stdin.read()
course=tool('course_get',{})
if not course['units']:
    tool('course_plan',{'title':'Fake authored course','units':[{'title':'Basics','lessons':[{'title':'First','objective':'Identify a fact'},{'title':'Second','objective':'Apply a fact'}]}]})
else:
    lesson=next(l for u in course['units'] for l in u['lessons'] if not l['authored'])
    tool('lesson_write',{'lessonId':lesson['id'],'blocks':[{'markdown':'A pair has two members.'}],'exercises':[{'type':'true_false','prompt':'A pair has two members. Check '+str(i),'answer':True} for i in range(3)]})
print('Done')
"#).unwrap();
    let engine=Engine::open(dir.path().join("data")).unwrap();
    engine.store.update_config(|c|{c.driver="custom".into();c.custom_command=format!("python3 '{}' {{mcp}}",script.display());}).unwrap();
    let course=engine.create_course("Pairs",CourseLevel::Beginner,BuildConfig::default(),CurationMode::Review).unwrap();
    let first=engine.start_build(&course.id,None,false).unwrap();
    wait(&engine,&first).await;
    let course=engine.course(&course.id).unwrap();assert_eq!(course.status,CourseStatus::Reviewing);assert_eq!(course.authored_lessons(),0);
    let next=engine.start_build(&course.id,None,false).unwrap();assert!(engine.start_build(&course.id,None,true).is_err());wait(&engine,&next).await;
    assert_eq!(engine.course(&course.id).unwrap().authored_lessons(),1);
    let resume=engine.start_build(&course.id,None,true).unwrap();wait(&engine,&resume).await;
    assert_eq!(engine.course(&course.id).unwrap().authored_lessons(),2);
    assert_eq!(engine.course(&course.id).unwrap().status,CourseStatus::Ready);
}
async fn wait(engine:&Engine,id:&str){
    tokio::time::timeout(std::time::Duration::from_secs(20),async{loop{let job=engine.jobs().into_iter().find(|j|j.id==id).unwrap();if !job.running{assert!(job.error.is_none(),"{:?}",job.error);return;}tokio::time::sleep(std::time::Duration::from_millis(20)).await;}}).await.unwrap();
}
