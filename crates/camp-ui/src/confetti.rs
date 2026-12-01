//! Deterministic celebratory particles; the caller supplies elapsed time.
use camp_theme::color;
use gpui::{Div,div,prelude::*};
use crate::style::{css,color as rgba};
pub fn burst(elapsed:f32,width:f32,height:f32)->Div{
    let mut overlay=div().absolute().inset_0().overflow_hidden();
    if !(0.0..2.0).contains(&elapsed){return overlay;}
    let colors=[color::OLIVE,color::LIME,color::SUN,color::EMBER];
    for i in 0..48{let f=i as f32;let vx=(f*2.39996).sin()*(90.0+(i%7)as f32*22.0);let x=width/2.0+vx*elapsed;let y=height*0.2-(150.0+(i%11)as f32*12.0)*elapsed+230.0*elapsed*elapsed;
        overlay=overlay.child(div().absolute().left(css(x)).top(css(y)).w(css(5.0+(i%3)as f32)).h(css(8.0)).bg(rgba(colors[i%colors.len()])).opacity((2.0-elapsed).min(1.0)));
    }overlay
}
