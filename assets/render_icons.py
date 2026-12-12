from pathlib import Path
from PySide6.QtGui import QImage, QPainter, QColor
from PySide6.QtSvg import QSvgRenderer
from PySide6.QtCore import QRectF
import sys
icons = '''film music image files disc-3 wrench settings plus folder-open folder-plus folder-output file-plus-2 search x trash-2 play square pause chevron-down chevron-right chevron-up check check-check refresh-cw sliders-horizontal circle-help arrow-up arrow-down arrow-right arrow-right-left file-video file-audio file-music file-image clapperboard video monitor-play monitor-dot download link scissors merge split combine audio-lines volume-x volume-2 captions crop eraser images panels-top-left scan-line file-text file-stack file-lock file-key file-spreadsheet file-archive folder-archive book-open book-marked book-text hard-drive-download disc album list-music cpu gauge info text-cursor-input fingerprint file-pen-line files file-input file-output mouse-pointer-2 folder file-check-2 list-filter list-restart circle-check circle-alert circle-x timer keyboard ellipsis copy save undo-2 save-all panel-left-close panel-left-open star rotate-ccw folder-down list-ordered mic badge-check clock-3 laptop smartphone file-up arrow-down-to-line layers picture-in-picture picture-in-picture-2 image-up audio-waveform scan-eye camera wand-sparkles blend package-open archive minimize maximize panel-top repeat music-2 list-video mouse-pointer-click file-code pen-line settings-2 file-search cloud-download file-volume-2 image-play gallery-horizontal-end zap circle-play monitor-cog chevrons-right disc-2 disc-album list-checks hand icon'''.split()
icons=list(dict.fromkeys(x for x in icons if x!='icon'))
base=Path(sys.argv[1]); target=Path(__file__).resolve().parent
sheet=QImage(16*64, 64*((len(icons)+15)//16),QImage.Format.Format_RGBA8888);sheet.fill(0)
p=QPainter(sheet)
for i,name in enumerate(icons):
    f=base/(name+'.svg')
    if not f.exists(): print('Missing',name);continue
    svg=f.read_text().replace('currentColor','#ffffff').replace('stroke-width="2"','stroke-width="1.85"')
    QSvgRenderer(svg.encode()).render(p,QRectF(i%16*64,i//16*64,64,64))
p.end();sheet.save(str(target/'icons.png'));(target/'icons.txt').write_text(' '.join(icons))
