// The answers that a server rendered this document with. Each pass seeds the answers to what the
// gates ask for, as a delivery would. The next pass asks for what they opened.
const arrived=document.querySelector('script[data-exact-answers]');
arrived?.remove();
/*shell*/
function readAnswers(/*asked*/){
const sent=arrived?.dataset;
if(/*plan*/||sent.exactUrl!==routeTop()[2])return;
/*answered*//*any*/
const answers=JSON.parse(arrived.textContent);
for(let left=+sent.exactWaves;;left--){
/*gates*/
/*feeds*/
if(!left)break;
for(const /*rows*/row of resources/*each*/){
const entry=row.active/*app*/,id=row.family??entry?.resource,reply=entry&&answers[id]?.[/*address*/entry.request.url];
if(!reply)continue;
const answer=decodeReply(entry,reply);
/*failure*/
/*pages*/
row.active=null;row.pending=false;row.failed=!!answer.failure;row.failure=answer.failure||null;
if(!answer.failure)row.value=answer.value;
/*guards*/
}
}
/*asks*//*settled*/
}
