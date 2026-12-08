# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Local recorded-audio review surface; editing is separate from frozen evidence."""
import argparse
from copy import deepcopy
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import mimetypes
from pathlib import Path
import secrets
import threading
from urllib.parse import urlparse, parse_qs
import uuid
from .bass_phrase import Session, derive, export


def from_inference(inference,session_path,*,meter):
    raw=json.loads(Path(inference).read_text());beats=raw['beats']
    if len(beats)<2:raise ValueError('Beat tracker returned fewer than two beats; supply a manual map')
    first=min(range(len(beats)),key=lambda i:abs(beats[i]-raw['downbeats'][0])) if raw['downbeats'] else 0
    unit=4/meter[1];anchors=[dict(seconds=s,quarter=(i-first)*unit) for i,s in enumerate(beats)]
    start=anchors[first]['quarter'];end=min(start+4*meter[0]*unit,anchors[-1]['quarter'])
    if end<=start:start=anchors[0]['quarter']
    notes=[dict(id=f'n{i:04d}',source_ids=[f'n{i:04d}'],start=n['start'],end=n['end'],pitch=n['pitch'],pitch_curve=n.get('pitch_curve',[])) for i,n in enumerate(raw['notes'])]
    draft=dict(anchors=anchors,meter=list(meter),downbeat=0.,phrase=[start,end],grid=None,key=None,notes=notes)
    return Session.create(session_path,raw,draft)


def serve(session,*,port=0):
    lock=threading.RLock();token=secrets.token_urlsafe(24);exports={}
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def send(self,status,data,kind='application/json'):
            data=data if isinstance(data,bytes) else json.dumps(data,allow_nan=False).encode()
            self.send_response(status);self.send_header('Content-Type',kind);self.send_header('Content-Length',str(len(data)));self.send_header('Cache-Control','no-store');self.end_headers();self.wfile.write(data)
        def authorized(self):
            parsed=urlparse(self.path)
            return parse_qs(parsed.query).get('token')==[token] and self.headers.get('Host')==f'127.0.0.1:{self.server.server_port}'
        def state(self):
            return dict(draft=session.current,proposal=derive(session.current),revision=session.document['revision'],reviewed=session.document['reviewed'] is not None,journal=session.document['journal'],timing=session.document['timing'],source=dict(beat_input=session.document['source'].get('beat_input','unknown'),duration_seconds=session.document['source'].get('duration_seconds')),exports=list(exports))
        def do_GET(self):
            if not self.authorized():return self.send(403,{'error':'Local session token required'})
            path=urlparse(self.path).path
            if path=='/':return self.send(200,Path(__file__).with_name('bass_phrase_review.html').read_bytes(),'text/html; charset=utf-8')
            if path=='/state':
                with lock:return self.send(200,self.state())
            if path.startswith('/audio/'):
                field={'/audio/mix':'audio_path','/audio/bass':'bass_path'}.get(path)
                if not field:return self.send(404,{'error':'No audio'})
                source=session.document['source'];audio=Path(source[field]);expected=source['identity']['audio' if field=='audio_path' else 'bass']
                from .bass_phrase_worker import sha
                if sha(audio)!=expected:return self.send(409,{'error':'Recording fingerprint changed'})
                size=audio.stat().st_size;start,end=0,size-1;partial=self.headers.get('Range')
                if partial:
                    try:
                        left,right=partial.removeprefix('bytes=').split('-');start=int(left);end=min(int(right),size-1) if right else size-1
                        if not 0<=start<=end<size:raise ValueError()
                    except ValueError:return self.send(416,{'error':'Invalid audio range'})
                self.send_response(206 if partial else 200);self.send_header('Content-Type',mimetypes.guess_type(audio)[0] or 'audio/wav');self.send_header('Accept-Ranges','bytes');self.send_header('Content-Length',str(end-start+1))
                if partial:self.send_header('Content-Range',f'bytes {start}-{end}/{size}')
                self.end_headers()
                with audio.open('rb') as f:f.seek(start);self.wfile.write(f.read(end-start+1))
                return
            if path.startswith('/exports/') and path.removeprefix('/exports/') in exports:
                return self.send(200,exports[path.removeprefix('/exports/')].read_bytes(),'application/vnd.recordare.musicxml+xml')
            return self.send(404,{'error':'Unknown route'})
        def do_POST(self):
            if not self.authorized():return self.send(403,{'error':'Local session token required'})
            origin=self.headers.get('Origin')
            if origin and origin!=f'http://127.0.0.1:{self.server.server_port}':return self.send(403,{'error':'Local origin required'})
            try:
                size=int(self.headers.get('Content-Length','0'))
                if not 0<size<=2_000_000:raise ValueError('Invalid request size')
                data=json.loads(self.rfile.read(size));action=data['action']
                with lock:
                    if data['revision']!=session.document['revision']:raise ValueError('Stale revision; reload the current draft')
                    if action=='edit':session.update(data['draft'],expected_revision=data['revision'])
                    elif action=='undo':session.undo()
                    elif action=='redo':session.redo()
                    elif action=='split':session.split(data['id'],float(data['seconds']))
                    elif action=='merge':session.merge(data['ids'])
                    elif action=='review':session.review()
                    elif action=='timer':session.timer(data['timer_action'],condition=data.get('condition'),participant=data.get('participant'))
                    elif action=='export':
                        directory=session.path.parent/'exports'/uuid.uuid4().hex
                        export(session,directory);exports[directory.name+'.musicxml']=directory/'phrase.melo.musicxml'
                    else:raise ValueError('Unknown edit action')
                    return self.send(200,self.state())
            except (ValueError,KeyError,StopIteration,TypeError) as error:return self.send(400,{'error':str(error)})
    server=ThreadingHTTPServer(('127.0.0.1',port),Handler)
    print(f'http://127.0.0.1:{server.server_port}/?token={token}',flush=True)
    server.serve_forever()


def main():
    parser=argparse.ArgumentParser();parser.add_argument('--session',type=Path,required=True);parser.add_argument('--inference',type=Path);parser.add_argument('--meter');parser.add_argument('--port',type=int,default=0);args=parser.parse_args()
    if not args.session.exists() and (not args.inference or not args.meter):parser.error('A new session requires --inference and an explicit --meter')
    session=Session.load(args.session) if args.session.exists() else from_inference(args.inference,args.session,meter=[int(x) for x in args.meter.split('/')])
    serve(session,port=args.port)
if __name__=='__main__':main()
