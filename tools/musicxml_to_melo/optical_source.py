# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Bounded Poppler/Audiveris recognition with original pages and explicit uncertainty.

Recognition output is a candidate, never a verified score. Independent note,
voice and rhythm inspection must approve a derivative before Layer 2 consumes it.
The adapter does not implement or fork an optical recognition engine.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
from zipfile import BadZipFile, ZipFile

from lxml import etree

from .ready_package import _require


def _artifact(path):
    path=Path(path).resolve()
    if path.is_dir():
        members=[dict(path=str(p.relative_to(path)),sha256=hashlib.sha256(p.read_bytes()).hexdigest())
                 for p in sorted(path.rglob('*')) if p.is_file()]
        _require(members,'recognition runtime directory is empty')
        digest=hashlib.sha256(json.dumps(members,sort_keys=True).encode()).hexdigest()
        return dict(path=str(path),sha256=digest,members=members)
    return dict(path=str(path),sha256=hashlib.sha256(path.read_bytes()).hexdigest())


def _xml(path):
    contents=path.read_bytes()
    if path.suffix.lower()=='.mxl':
        with ZipFile(path) as archive:
            container=etree.fromstring(archive.read('META-INF/container.xml'))
            roots=container.xpath('//*[local-name()="rootfile"]')
            _require(len(roots)==1,'recognition archive requires exactly one score')
            contents=archive.read(roots[0].get('full-path'))
    tree=etree.fromstring(contents,parser=etree.XMLParser(resolve_entities=False,no_network=True))
    _require(tree.tag=='score-partwise' and tree.find('part') is not None,
             'recognition export is not a partwise MusicXML score')
    return contents


def recognize(source,directory,*,executable,runtime_files,renderer=None,pages,
              max_dimension=3200,tessdata=None,image_scale=1):
    source,directory,executable=map(Path,(source,directory,executable))
    pdf=source.suffix.lower()=='.pdf'
    _require(pdf or source.suffix.lower() in ('.png','.jpg','.jpeg','.tif','.tiff'),
             'recognition source must be a PDF or supported score image')
    _require(not pdf or renderer is not None,'PDF recognition requires the Poppler renderer')
    _require(pages and all(type(p) is int and p>0 for p in pages)
             and len(set(pages))==len(pages),'explicit unique positive page numbers required')
    _require(type(max_dimension) is int and 1000<=max_dimension<=4000,
             'bounded raster dimension must be between 1000 and 4000 pixels')
    _require(type(image_scale) is int and 1<=image_scale<=8,'explicit image scale must be an integer from 1 to 8')
    _require(not pdf or image_scale==1,'PDF scaling uses the Poppler maximum dimension')
    _require(runtime_files,'recognition requires pinned engine/model runtime files')
    _require(not directory.exists(),'recognition output directory must be new')
    dependencies=[_artifact(p) for p in [source,executable,*([renderer] if pdf else []),*runtime_files]]
    decoder=None
    if not pdf:
        import PIL
        from PIL import Image
        _require(PIL.__version__=='12.3.0','image recognition requires Pillow 12.3.0 from optical-image-requirements.txt')
        decoder=dict(name='Pillow',version=PIL.__version__)
        dependencies.extend(_artifact(p) for p in sorted(Path(PIL.__file__).parent.iterdir())
                            if p.is_file() and p.suffix in ('.py','.so','.pyd'))
    environment=os.environ.copy()
    if tessdata is not None:
        tessdata=Path(tessdata).resolve()
        languages=sorted(tessdata.glob('*.traineddata'))
        _require(languages,'OCR language directory contains no trained data')
        dependencies.extend(_artifact(p) for p in languages)
        environment['TESSDATA_PREFIX']=str(tessdata)
    directory.mkdir(parents=True)
    shutil.copyfile(source,directory/('source'+source.suffix.lower()))
    receipt=dict(schema='melopresto.optical-recognition.v1',dependencies=dependencies,
        max_dimension=max_dimension,pages=[],ready_for_analysis=False,
        image_scale=image_scale,
        coverage='Explicit scanned pages only; no assumed whole-work or cross-page voice join',
        verification='Recognition candidates require independent pitch, voice, rhythm and page-coverage checks')
    for page in pages:
        folder=directory/f'page-{page}';folder.mkdir()
        prefix=folder/'source'
        image=prefix.with_suffix('.png')
        record=dict(page=page,
                    status='render-failed',candidates=[])
        receipt['pages'].append(record)
        if pdf:
            render=[str(renderer),'-f',str(page),'-l',str(page),'-scale-to',str(max_dimension),
                    '-png','-singlefile',str(source),str(prefix)]
            result=subprocess.run(render,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,env=environment)
            (folder/'render.log').write_text(result.stdout)
            record.update(render_command=render,render_returncode=result.returncode)
            rendered=result.returncode==0 and image.is_file()
        else:
            record['decoder']=decoder
            try:
                with Image.open(source) as original:
                    _require(page<=getattr(original,'n_frames',1),'selected image page is absent')
                    original.seek(page-1)
                    record['original_dimensions']=list(original.size)
                    raster=original.convert('RGB')
                    scale=min(image_scale,max_dimension/max(raster.size))
                    if scale!=1:
                        raster=raster.resize(tuple(max(1,round(side*scale)) for side in raster.size),Image.Resampling.LANCZOS)
                    raster.save(image,format='PNG')
                    record['raster_dimensions']=list(raster.size)
                (folder/'render.log').write_text('Selected image page decoded to RGB; bounded Lanczos resampling follows the explicit image scale.\n')
                rendered=True
            except (OSError,ValueError,EOFError) as error:
                (folder/'render.log').write_text(str(error)+'\n')
                rendered=False
        if rendered:
            record['image']=_artifact(image)
            output=folder/'recognition';output.mkdir()
            command=[str(executable),'-batch','-transcribe','-export','-save','-output',str(output),'--',str(image)]
            result=subprocess.run(command,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,env=environment)
            (folder/'recognition.log').write_text(result.stdout)
            record.update(command=command,returncode=result.returncode,status='recognition-failed')
            for candidate in sorted(output.rglob('*')):
                if candidate.suffix.lower() not in ('.mxl','.musicxml','.xml'):continue
                try:
                    contents=_xml(candidate)
                except (ValueError,KeyError,BadZipFile,etree.XMLSyntaxError) as error:
                    record.setdefault('invalid_exports',[]).append(dict(path=str(candidate),error=str(error)))
                    continue
                normalized=folder/f'candidate-{len(record["candidates"])+1}.musicxml'
                normalized.write_bytes(contents)
                record['candidates'].append(dict(export=_artifact(candidate),musicxml=_artifact(normalized)))
            record['recognition_projects']=[_artifact(p) for p in sorted(output.rglob('*.omr'))]
            if result.returncode==0 and record['candidates']:record['status']='unverified-recognition'
    stable=all(_artifact(d['path'])==d for d in dependencies)
    receipt['dependencies_unchanged']=stable
    (directory/'recognition-receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
    _require(stable,'recognition dependencies changed during processing; candidates remain unverified')
    return receipt


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source',type=Path,required=True)
    parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--audiveris',type=Path,required=True)
    parser.add_argument('--runtime-file',type=Path,action='append',required=True)
    parser.add_argument('--pdftoppm',type=Path,help='Required for PDF; images use the pinned Pillow decoder')
    parser.add_argument('--page',type=int,action='append',required=True)
    parser.add_argument('--max-dimension',type=int,default=3200)
    parser.add_argument('--image-scale',type=int,default=1,help='Explicit 1–8 image enlargement, still bounded by max dimension')
    parser.add_argument('--tessdata',type=Path)
    args=parser.parse_args()
    result=recognize(args.source,args.output,executable=args.audiveris,runtime_files=args.runtime_file,
        renderer=args.pdftoppm,pages=args.page,max_dimension=args.max_dimension,tessdata=args.tessdata,image_scale=args.image_scale)
    print(json.dumps(dict(pages=[dict(page=p['page'],status=p['status']) for p in result['pages']],
        ready_for_analysis=result['ready_for_analysis'],receipt=str(args.output/'recognition-receipt.json')),indent=2))


if __name__=='__main__':
    main()
