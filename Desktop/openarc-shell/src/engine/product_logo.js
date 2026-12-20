(function(){var logo='__ICON__';
function swap(root,depth){if(!root||depth>8)return 0;var n=0;
root.querySelectorAll('img#product-logo').forEach(function(img){if(img.dataset.openarcLogo)return;
var r=img.getBoundingClientRect();if(!r.width||!r.height)return;
img.style.width=r.width+'px';img.style.height=r.height+'px';img.style.objectFit='contain';
var p=img.parentNode;if(p&&p.tagName==='PICTURE'){p.querySelectorAll('source').forEach(function(s){s.remove();});}
img.removeAttribute('srcset');img.src=logo;img.dataset.openarcLogo='1';n++;});
var all=root.querySelectorAll('*');for(var i=0;i<all.length;i++){if(all[i].shadowRoot)n+=swap(all[i].shadowRoot,depth+1);}
return n;}
var settings=location.host==='settings';var swapped=0;var tries=0;
var timer=setInterval(function(){swapped+=swap(document,0);tries++;
if(!settings&&(swapped>0||tries>100)){clearInterval(timer);}
else if(settings&&tries===100){clearInterval(timer);setInterval(function(){swap(document,0);},500);}},50);})();
