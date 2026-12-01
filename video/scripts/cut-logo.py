"""Cuts a generated app logo out of its white background: neutral (untinted)
pixels connected to the border become transparent, and the grey drop shadow
becomes a soft translucent black so it still reads on any backdrop."""
import sys
import numpy as np
from PIL import Image
from scipy import ndimage
src, dst = sys.argv[1], sys.argv[2]
rgb = np.asarray(Image.open(src).convert('RGB')).astype(np.int16)
spread = rgb.max(axis=2) - rgb.min(axis=2)
neutral = spread < 9
labels, _ = ndimage.label(neutral)
border = np.unique(np.concatenate([labels[0], labels[-1], labels[:, 0], labels[:, -1]]))
background = np.isin(labels, border[border > 0])
lum = rgb.mean(axis=2)
alpha = np.where(background, np.clip((250 - lum) * 2.2, 0, 255), 255).astype(np.uint8)
color = np.where(background[..., None], 0, rgb).astype(np.uint8)
out = Image.fromarray(np.dstack([color, alpha]), 'RGBA')
out = out.crop(out.getchannel('A').point(lambda a: 255 if a > 6 else 0).getbbox())
out.save(dst)
print(dst, out.size)
