from PySide6.QtSvg import QSvgRenderer
from PySide6.QtGui import QImage,QPainter
from pathlib import Path

def write(name,width,height,body):
    svg=f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">{body}</svg>'
    dest=Path(__file__).parent
    (dest/(name+'.svg')).write_text(svg,encoding='utf8')
    im=QImage(width*3,height*3,QImage.Format.Format_RGBA8888);im.fill(0)
    paint=QPainter(im);QSvgRenderer(svg.encode()).render(paint);paint.end();im.save(str(dest/(name+'.png')))
write('mark',96,96,'''<rect x="2" y="2" width="92" height="92" rx="23" fill="#b95130"/>
<path d="M12 31 Q12 24 19 24 H38 L45 31 H76 Q82 31 82 37 V67 Q82 74 76 74 H20 Q14 74 14 67Z" fill="#f4b092"/>
<rect x="24" y="19" width="48" height="45" rx="4" fill="#fff8ec" transform="rotate(-9 48 42)"/>
<path d="M12 40 Q12 36 17 36 H78 Q85 36 84 42 L80 69 Q79 76 72 76 H23 Q16 76 16 69Z" fill="#fff0dc"/>
<path d="M33 50H61L55 44 M63 62H35L41 68" stroke="#b95130" stroke-width="5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>''')
write('empty',300,180,'''<g stroke="#594137" stroke-linejoin="round" stroke-linecap="round" stroke-width="2.7" fill="none">
<path d="M35 157Q148 178 265 151" stroke="#ecd8c8" stroke-width="9"/>
<path d="M55 138L43 55Q42 47 50 46L99 41L114 55L218 52Q228 52 227 64L225 143Q225 154 212 155L65 153Z" fill="#db825c"/>
<g transform="rotate(-13 116 77)"><rect x="76" y="16" width="89" height="113" rx="7" fill="#fffdf6"/><path d="M88 31H142 M88 43H123" stroke="#bcb6a8"/><rect x="88" y="55" width="64" height="39" rx="4" fill="#b2c0ac"/><circle cx="136" cy="67" r="5" fill="#fff6d9" stroke="none"/><path d="M89 88L103 74L115 86L124 81L142 94"/></g>
<g transform="rotate(11 181 60)"><rect x="145" y="20" width="72" height="94" rx="7" fill="#f6dfb8"/><path d="M166 62V41L196 35V56" stroke-width="4"/><ellipse cx="160" cy="62" rx="6" ry="5" fill="#594137"/><ellipse cx="190" cy="56" rx="6" ry="5" fill="#594137"/></g>
<path d="M52 145L69 85Q71 78 79 78L236 73Q248 73 245 82L230 145Q228 155 216 155L63 156Q50 156 52 145Z" fill="#f0a37d"/>
<path d="M55 141L72 86L239 80" stroke="#ffd1ad" stroke-width="4"/><path d="M148 94L146 132M128 113L166 113M132 100L160 126M133 126L160 100" stroke="#fff9ec" stroke-width="6"/>
<path d="M32 74L17 67 M30 89L13 90 M250 45L259 30 M258 56L276 49 M250 126Q270 120 274 104" stroke="#b96543"/><path d="M42 19L45 30 55 33 45 36 42 47 39 36 29 33 39 30Z" stroke-width="1.7" stroke="#88674f" fill="#e8bc7d"/></g>''')
from PIL import Image
base=Path(__file__).parent
Image.open(base/'mark.png').save(base/'mark.ico', sizes=[(n,n) for n in (16,20,24,32,40,48,64,128,256)])
