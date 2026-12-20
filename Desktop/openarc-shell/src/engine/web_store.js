(function(){
if(window.__openArcWebStore)return;window.__openArcWebStore=true;
var names=[[/Add to Chrome/g,'Add to OpenArc'],[/Remove from Chrome/g,'Remove from OpenArc']];
function hide(element){
  while(element.parentElement&&element.parentElement!==document.body&&element.parentElement.textContent.length<140)element=element.parentElement;
  element.style.setProperty('display','none','important');
}
function fix(root){
  var walker=document.createTreeWalker(root,NodeFilter.SHOW_TEXT),node;
  while(node=walker.nextNode()){
    var text=node.nodeValue;
    if(text.indexOf('Chrome')<0)continue;
    if(text.indexOf('Switch to Chrome')>=0){hide(node.parentElement);continue;}
    for(var i=0;i<names.length;i++)text=text.replace(names[i][0],names[i][1]);
    if(text!==node.nodeValue)node.nodeValue=text;
  }
}
function start(){
  fix(document.documentElement);
  new MutationObserver(function(list){
    for(var i=0;i<list.length;i++){
      var m=list[i];
      if(m.type==='characterData'){fix(m.target.parentNode||document.documentElement);}
      else for(var j=0;j<m.addedNodes.length;j++){
        var n=m.addedNodes[j];
        fix(n.nodeType===1?n:(n.parentNode||document.documentElement));
      }
    }
  }).observe(document,{childList:true,subtree:true,characterData:true});
}
if(document.documentElement)start();else document.addEventListener('readystatechange',start,{once:true});
})();
