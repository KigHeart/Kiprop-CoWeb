import { Room, RoomEvent, createLocalTracks } from "https://cdn.jsdelivr.net/npm/livekit-client@2.15.6/dist/livekit-client.esm.mjs";
const $ = (id) => document.getElementById(id);
const params = new URLSearchParams(location.search);
const inviteToken = params.get("invite");
const guestMode = Boolean(inviteToken);
let room = null, apiBase = "", hostKey = "", currentRoom = "", egressId = "", micEnabled = true, cameraEnabled = true, screenEnabled = false;
const connectPanel = $("connect-panel"), roomPanel = $("room-panel");
if (guestMode) { $("host-key-wrap").hidden = true; $("participant-name").value = "Guest"; $("room-name").value = params.get("room") || ""; $("room-name").readOnly = true; $("api-url").value = params.get("api") || ""; $("api-url").readOnly = true; $("host-key-wrap").remove(); }
function api(path, body, auth = true) {
 const headers = {"Content-Type":"application/json"};
 if (auth && hostKey) headers["X-Studio-Key"] = hostKey;
 return fetch(apiBase + path, {method:"POST",headers,body:JSON.stringify(body)}).then(async r=>{const data=await r.json().catch(()=>({}));if(!r.ok)throw new Error(data.error||("Request failed ("+r.status+")"));return data;});
}
function addParticipantTile(identity,name,track,isLocal=false) {
 const grid=$("participant-grid"); let tile=document.querySelector('[data-identity="'+CSS.escape(identity)+'"]');
 if(!tile){tile=document.createElement("div");tile.className="participant";tile.dataset.identity=identity;const label=document.createElement("span");label.className="name";label.textContent=name||identity;tile.append(label);grid.append(tile);$("stage-empty").hidden=true;}
 if(track){if(track.kind==="video"){const video=document.createElement("video");video.autoplay=true;video.playsInline=true;video.muted=isLocal;track.attach(video);tile.querySelector("video")?.remove();tile.prepend(video);}else if(track.kind==="audio"){const audio=track.attach();audio.autoplay=true;audio.style.display="none";tile.append(audio);}tile._track=track;}
}
function removeParticipantTile(identity){document.querySelector('[data-identity="'+CSS.escape(identity)+'"]')?.remove();if(!$("participant-grid").querySelector(".participant"))$("stage-empty").hidden=false;}
async function connectRoom() {
 apiBase=$("api-url").value.trim().replace(/\/$/,"");hostKey=guestMode?"":$("host-key").value;currentRoom=$("room-name").value.trim();
 const payload={room_name:currentRoom,participant_name:$("participant-name").value.trim(),role:guestMode?"guest":"host"};
 if(guestMode)payload.invite_token=inviteToken;
 const token=await api("/api/token",payload,!guestMode);
 room=new Room({adaptiveStream:true,dynacast:true});
 room.on(RoomEvent.TrackSubscribed,(track,publication,participant)=>addParticipantTile(participant.identity,participant.name,track,false));
 room.on(RoomEvent.TrackUnsubscribed,(track,publication,participant)=>{track.detach().forEach(el=>el.remove());if(track.kind==="video")removeParticipantTile(participant.identity);});
 room.on(RoomEvent.ParticipantDisconnected,p=>removeParticipantTile(p.identity));
 room.on(RoomEvent.Disconnected,()=>{$("connection-state").textContent="DISCONNECTED";$("room-state").textContent="DISCONNECTED";});
 await room.connect(token.server_url,token.participant_token);
 const tracks=await createLocalTracks({audio:true,video:true});
 for(const track of tracks){await room.localParticipant.publishTrack(track);if(track.kind==="video")addParticipantTile(room.localParticipant.identity,$("participant-name").value,track,true);}
 $("connection-state").textContent="CONNECTED";$("connection-state").classList.add("connected");$("room-state").textContent="IN ROOM";$("room-heading").textContent=currentRoom;
 connectPanel.hidden=true;roomPanel.hidden=false;
 ["mic-button","camera-button","share-button","leave-button"].forEach(id=>$(id).disabled=false);
 if(!guestMode){["invite-button","record-button","publish-button"].forEach(id=>$(id).disabled=false);}
}
$("join-form").addEventListener("submit",async e=>{e.preventDefault();$("join-button").disabled=true;$("join-message").textContent="Connecting to your private room…";try{await connectRoom();}catch(err){$("join-message").textContent=err.message;$("join-button").disabled=false;}});
$("mic-button").addEventListener("click",async()=>{micEnabled=!micEnabled;await room.localParticipant.setMicrophoneEnabled(micEnabled);$("mic-button").textContent=micEnabled?"Mute microphone":"Unmute microphone";});
$("camera-button").addEventListener("click",async()=>{cameraEnabled=!cameraEnabled;await room.localParticipant.setCameraEnabled(cameraEnabled);$("camera-button").textContent=cameraEnabled?"Turn camera off":"Turn camera on";});
$("share-button").addEventListener("click",async()=>{try{screenEnabled=!screenEnabled;await room.localParticipant.setScreenShareEnabled(screenEnabled);$("share-button").textContent=screenEnabled?"Stop sharing":"Share screen";}catch(e){screenEnabled=false;$("share-button").textContent="Share screen";}});
$("leave-button").addEventListener("click",async()=>{await room?.disconnect();roomPanel.hidden=true;connectPanel.hidden=false;$("join-button").disabled=false;$("connection-state").textContent="DISCONNECTED";});
$("invite-button").addEventListener("click",async()=>{try{const result=await api("/api/invite",{room_name:currentRoom});const url=new URL(location.href);url.search="";url.searchParams.set("room",currentRoom);url.searchParams.set("api",apiBase);url.searchParams.set("invite",result.invite_token);$("invite-url").value=url.toString();$("invite-dialog").showModal();}catch(e){alert(e.message);}});
$("copy-invite").addEventListener("click",async()=>{await navigator.clipboard.writeText($("invite-url").value);$("invite-message").textContent="Invitation link copied.";});
$("record-button").addEventListener("click",async()=>{try{if(!egressId){if(!$("consent").checked){alert("Confirm recording consent from every participant first.");return;}const result=await api("/api/recording/start",{room_name:currentRoom,consent_confirmed:true});egressId=result.egress_id;$("egress-id").value=egressId;$("record-button").textContent="Stop recording";$("record-state").textContent="Recording started";}else{await api("/api/recording/stop",{egress_id:egressId});$("record-state").textContent="Recording stop requested";$("record-button").disabled=true;}}catch(e){$("record-state").textContent=e.message;}});
$("publish-form").addEventListener("submit",async e=>{e.preventDefault();$("publish-button").disabled=true;$("publish-message").textContent="Publishing episode…";try{const result=await api("/api/episodes/publish",{title:$("episode-title").value,guest:$("episode-guest").value,video_url:$("episode-video").value,poster:$("episode-poster").value||undefined,date:$("episode-date").value,detail:$("episode-detail").value,feature:$("episode-feature").checked});$("publish-message").textContent="Episode published to the public archive.";if(result.commit_url)$("publish-message").textContent+=" Repository commit: "+result.commit_url;}catch(err){$("publish-message").textContent=err.message;}finally{$("publish-button").disabled=false;}});
if(guestMode){$("join-form").requestSubmit();}
