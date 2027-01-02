'use strict'
const $ = id => document.getElementById(id)
const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args)
let view = {}, page = 0, busy = false

function note(text, error=false) {
  $('note').textContent = text
  $('note').className = error ? 'error' : ''
}
function explain(title, lines) {
  $('title').textContent = title
  $('body').replaceChildren()
  lines.forEach((line, index) => {
    const div=document.createElement('div')
    const bullet=document.createElement('b')
    bullet.textContent=index+1
    div.append(bullet,document.createTextNode(line))
    $('body').append(div)
  })
}
async function pairing(link) {
  const rows=await invoke('pairing_qr')
  if(!rows||page!==4||view.link!==link)return
  const draw=(name,parent,values)=>{
    const el=document.createElementNS('http://www.w3.org/2000/svg',name)
    for(const key in values)el.setAttribute(key,values[key])
    parent.append(el)
    return el
  }
  // Black on white in dark mode too, which every camera can read.
  $('qr').replaceChildren()
  const svg=draw('svg',$('qr'),{viewBox:`0 0 ${rows.length} ${rows.length}`,role:'img','aria-label':'配對用的 QR code','shape-rendering':'crispEdges'})
  draw('rect',svg,{width:'100%',height:'100%',fill:'#fff'})
  const dots=rows.flatMap((row,y)=>[...row].map((c,x)=>c==='1'?`M${x} ${y}h1v1h-1z`:''))
  draw('path',svg,{d:dots.join(''),fill:'#000'})
  $('qr').hidden=false
}
function choices(){return {codex:$('codex').checked,claude:$('claude').checked}}
function names(){return [view.agents?.codex?'Codex':'',view.agents?.claude?'Claude':''].filter(Boolean).join('、')}
function render(n) {
  page=n || 1
  const confirm=page===4 && view.phase==='confirm'
  const step=[0,1,2,4,5,6,3,3,6][page]
  $('number').textContent=page===7?'AI 設定':page===8?'完成通知':'步驟 '+step+' / 6'
  $('steps').hidden=page>=7
  $('agents').hidden=page!==6&&page!==7
  Array.from($('steps').children).forEach((el,i)=>{
    const done=i+1<step||page===5
    el.className=done?'done':''
    el.firstChild.textContent=done?'✓':i+1
    if(i+1===step)el.setAttribute('aria-current','step')
    else el.removeAttribute('aria-current')
  })
  $('form').hidden=page!==3
  // Keep what was typed while checking, so a failure can be corrected and retried.
  const checking=page===3&&view.phase==='checking'
  if(page!==3)$('token').value=''
  $('token').disabled=checking
  $('code').hidden=page!==4
  $('code').textContent=''
  $('qr').hidden=true
  $('link').hidden=page===3||page>=6||confirm
  $('link').textContent=page<=2?'開啟 @BotFather ↗':'開啟我的 Bot ↗'
  $('back').hidden=page===8&&view.notify
  $('back').textContent=page===7?'取消':page===5?(view.notify?'完成通知步驟':'電腦跑完也通知…'):page===8?'暫不開啟':page===1?'稍後設定':page===4?(confirm?'拒絕':'隱藏'):'上一步'
  $('next').textContent=['','已建立，設定話題 →','選擇 AI →','驗證並連線',confirm?'確認配對':'複製配對指令','完成','下一步，驗證 Bot →','儲存並重新連線',view.notify?'完成':'開啟通知'][page]
  $('next').disabled=checking
  if(checking)$('next').textContent='驗證中…'
  if(page===1){
    explain('建立專用的 Telegram Bot',[
      '開啟官方 @BotFather，按「開始」，傳送 /newbot。',
      '為 Bot 取一個顯示名稱，例如 My AI Hub。',
      '取一個以 bot 結尾的唯一帳號，例如 mydesk_123_bot。'])
    note('保留 BotFather 回傳的 Token，第四步再貼到這台電腦。請使用新 Bot，避免其他服務與你同時收件。')
  }else if(page===2){
    explain('開啟 Threaded Mode',[
      '在 @BotFather 聊天室按「Open App」開啟 Mini App。',
      '選 Bot → Bot Settings → Threads Settings，開啟 Threaded Mode。',
      '建議也開啟 Disallow users to create new threads。'])
    note('若找不到 Threads Settings，請確認是從「Open App」進入。')
  }else if(page===6||page===7){
    explain('選擇 AI 助理',['勾選要在 Telegram 使用的助理。每個助理使用獨立話題。'])
    note(page===7?'取消勾選會停止接收該話題的新任務，保留原有對話。儲存後會重新連線，不必重貼 Token。':'可單選或全選。請安裝並登入勾選的 CLI，連線後會在其設定加入通知與授權 hook，Claude Code 另會安裝外掛，可從選單列的 門形圖示關閉。')
  }else if(page===8&&!view.notify){
    explain('電腦跑完也通知 Telegram',['直接在電腦上完成的回答，也會傳到 Telegram 對應話題。','按「開啟通知」，程式會在 Claude Code 與 Codex 設定加入通知與授權 hook，並先備份原檔。Claude Code 另會安裝一個外掛，讓 Telegram 的訊息直接進開著的對話。','開啟後，下一頁會列出還需要你操作的步驟。'])
    note('選用功能。每次回答完成都會通知，包含專案名稱和完整回答。')
  }else if(page===8){
    explain('完成通知已開啟',[
      ...(view.agents?.codex?['開啟終端機，輸入 codex。看到「Hooks need review」時，選「Review hooks」檢查，或「Trust all and continue」。更新後可能要再信任一次。']:[]),
      '完全結束電腦上的 '+names()+' 再重新打開。',
      '在電腦上傳「只回覆 OK」，約 10 秒後到 Telegram 確認通知。'])
    note((view.agents?.codex?'這個 hook 含有 telegram-ai-hub.sh。沒看到提示時，在 Codex 輸入 /hooks。未信任前 Codex 不會通知。':'')+'電腦的授權也會傳到 Telegram，兩者都能從選單列的 門形圖示關閉。')
  }else if(page===3){
    explain('驗證 Bot Token',['在 @BotFather 傳送 /mybots，選你的 Bot → API Token。','只把 Token 貼到下方安全欄位，請勿傳給你的 Bot。'])
    if(view.phase==='error')note(view.status,true)
    else if(view.phase==='checking'||view.phase==='paused')note(view.status)
    else note('通過 Bot 身分、話題及 Webhook 檢查後才會更新系統憑證庫。更換 Bot 會中斷目前任務。')
    if(!checking)$('token').focus()
  }else if(confirm){
    explain('允許此帳號操作電腦？',['確認下方的 Telegram ID 和帳號是你本人。','若剛才沒有發起這次配對，請選擇拒絕。'])
    $('code').textContent='ID '+view.owner+' · '+view.user
    note('請核對身分，兩分鐘內有效。核准後可使用 '+names()+'。')
  }else if(page===4){
    explain('配對你的 Telegram 帳號',['用手機掃描 QR code，或按「開啟我的 Bot」。','在 Telegram 按「開始」。','回到電腦，核對帳號與 Telegram ID。'])
    $('code').textContent=view.code
    note('五分鐘內有效，請勿分享。沒看到「開始」就複製上方指令傳給 Bot。')
    pairing(view.link).catch(()=>{})
  }else{
    explain('已連上 @'+view.bot,['已啟用 '+names()+'。請進入對應話題，傳送 /status。','輸入 /new 開新對話，或用 /history 接續之前的工作。',
      ...(view.notify?['電腦跑完也會通知 Telegram。'+(view.agents?.codex?'Codex 需先信任 hook，請按「完成通知步驟」。':'')]:[])])
    note('點選單列的 門形圖示可開啟「登入時自動啟動」。請確認已選 AI 的登入及權限。')
  }
}
async function refresh() {
  try {
    const current=await invoke('snapshot')
    const changed=view.revision!==current.revision
    view=current
    if(changed){
      if(current.agents){
        $('codex').checked=current.agents.codex
        $('claude').checked=current.agents.claude
      }
      render(current.page)
    }
    else if(page===3 && view.phase==='checking')note(view.status)
  }catch{note('無法連接本機服務，請從托盤重新開啟設定。',true)}
  setTimeout(refresh,500)
}
async function click(next){
  if(busy)return
  busy=true
  try{
    if(page===4 && view.phase==='confirm'){
      await invoke('approve',{challenge:view.challenge,allow:next})
      $('next').disabled=true
      note(next?'正在建立話題…':'已拒絕配對。')
    }else if(!next&&page===5)render(8)
    else if(!next){
      if(page===1||page===4||page>=7)await invoke('dismiss')
      else render(page===6?2:page===3?6:page-1)
    }else if(page<3)render(page===1?2:6)
    else if(page===6||page===7){
      const agents=choices()
      if(!agents.codex&&!agents.claude)return note('請至少勾選一個 AI。',true)
      if(page===7)await invoke('set_agents',{agents})
      else render(3)
    }
    else if(page===8&&!view.notify)await invoke('enable_notify')
    else if(page===3){
      const token=$('token').value.trim()
      if(!/^[0-9]+:[A-Za-z0-9_-]{20,}$/.test(token))return note('格式不符，請只貼上完整 Token。',true)
      $('token').disabled=$('next').disabled=true
      $('next').textContent='驗證中…'
      note('正在驗證連線…若系統詢問鑰匙圈權限，請按允許。')
      try{await invoke('connect',{token,agents:choices()})}
      catch(e){render(3);throw e}
    }else if(page===4){
      const selection=window.getSelection()
      selection.selectAllChildren($('code'))
      if(document.execCommand('copy'))$('next').textContent='已複製，再複製一次'
      else note('請使用系統複製快捷鍵複製已選取的指令。')
    }else await invoke('dismiss')
  }catch(e){note(typeof e==='string'?e:'操作未完成，請檢查本機服務。',true)}
  finally{busy=false}
}
$('next').onclick=()=>click(true)
$('back').onclick=()=>click(false)
$('link').onclick=()=>invoke('telegram_link',{father:page<=2}).catch(()=>note('請在 Telegram 自行搜尋帳號。',true))
$('form').onsubmit=e=>{e.preventDefault();click(true)}
refresh()

