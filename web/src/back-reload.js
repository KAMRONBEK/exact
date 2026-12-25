{const u=()=>location.pathname+location.search,p=u();addEventListener('popstate',()=>u()===p||location.reload())}
