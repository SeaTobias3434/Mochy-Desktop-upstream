// A scanline renderer for flat scenes on CPU-only adapters. The normal GPU renderer
// still handles custom shaders, composited layers and other advanced effects.
use super::scene::*;
use super::renderer::ImageId;
use super::text::TextSystem;
use std::collections::HashMap;

#[derive(Default)]
struct Sprite { w: usize, h: usize, bpp: usize, data: Vec<u8> }
impl Sprite {
    fn new(w: u32, h: u32, bpp: usize, data: &[u8]) -> Self {
        Self { w: w as usize, h: h as usize, bpp, data: data.to_vec() }
    }
    fn resize(&mut self, side: usize, bpp: usize, clear: bool) {
        if clear || self.w != side || self.bpp != bpp {
            self.w = side; self.h = side; self.bpp = bpp;
            self.data.clear(); self.data.resize(side * side * bpp, 0);
        }
    }
    fn upload(&mut self, x: u32, y: u32, w: u32, h: u32, data: &[u8]) {
        for row in 0..h as usize {
            let dst = ((y as usize + row) * self.w + x as usize) * self.bpp;
            let n = w as usize * self.bpp;
            self.data[dst..dst+n].copy_from_slice(&data[row*n..(row+1)*n]);
        }
    }
    #[inline]
    fn sample(&self, u: f32, v: f32) -> u32 {
        if self.w == 0 || self.h == 0 { return 0; }
        let x = ((u * self.w as f32) as usize).min(self.w-1);
        let y = ((v * self.h as f32) as usize).min(self.h-1);
        let i = (y*self.w+x)*self.bpp;
        if self.bpp == 1 { self.data[i] as u32 }
        else { u32::from_le_bytes(self.data[i..i+4].try_into().unwrap()) }
    }
}

#[derive(Default)]
pub(super) struct Software {
    mask: Sprite, color: Sprite, images: HashMap<ImageId, Sprite>,
    pub pixels: Vec<u32>,
    pub presentation: Vec<u32>,
}

#[inline] fn byte(v: f32) -> u32 { (v.clamp(0.0,1.0)*255.0+0.5) as u32 }
#[inline] fn rgba(v: [f32;4]) -> u32 {
    byte(v[0]) | byte(v[1])<<8 | byte(v[2])<<16 | byte(v[3])<<24
}
#[inline] fn mul(p: u32, a: u32) -> u32 {
    // Round both pairs of channels independently, no cross-channel carries.
    let x = (p & 0x00ff00ff)*a + 0x00800080;
    let y = ((p>>8)&0x00ff00ff)*a + 0x00800080;
    (((x+((x>>8)&0x00ff00ff))>>8)&0x00ff00ff) |
    ((y+((y>>8)&0x00ff00ff))&0xff00ff00)
}
#[inline] fn over(dst: &mut u32, src: u32) {
    let a = src >> 24;
    if a == 255 { *dst=src; } else if a != 0 { *dst=src + mul(*dst,255-a); }
}
#[inline] fn lerp(a: [f32;4], b: [f32;4], t: f32) -> u32 {
    rgba(std::array::from_fn(|i| a[i]+(b[i]-a[i])*t))
}
#[inline] fn ramp(x: f32,y: f32,g: [f32;4]) -> f32 {
    let (dx,dy)=(g[2]-g[0],g[3]-g[1]);
    let d=dx*dx+dy*dy;
    if d<0.001 { 1.0 } else { (((x-g[0])*dx+(y-g[1])*dy)/d).clamp(0.0,1.0) }
}
#[inline] fn sdf(x:f32,y:f32,r:[f32;4],rs:[f32;4])->f32 {
    let (hx,hy)=(r[2]*0.5,r[3]*0.5);
    let (px,py)=(x-r[0]-hx,y-r[1]-hy);
    let rad=rs[match (px>0.0,py>0.0) { (false,false)=>0,(true,false)=>1,(true,true)=>2,(false,true)=>3 }].min(hx.min(hy));
    let (a,b)=(px.abs()-hx+rad,py.abs()-hy+rad);
    if a<=0.0 && b<=0.0 {a.max(b)-rad}
    else if a<=0.0 {b-rad}
    else if b<=0.0 {a-rad}
    else {(a*a+b*b).sqrt()-rad}
}
#[inline] fn smooth(t:f32)->f32 { let t=t.clamp(0.0,1.0); t*t*(3.0-2.0*t) }
#[inline] fn bound(v:f32,n:usize)->usize { ((v-0.5).ceil() as usize).min(n) }

impl Software {
    pub fn image(&mut self,id:ImageId,w:u32,h:u32,data:&[u8]) { self.images.insert(id,Sprite::new(w,h,4,data)); }
    pub fn remove(&mut self,id:ImageId) { self.images.remove(&id); }
    pub fn trim(&mut self) { self.pixels=Vec::new(); self.presentation=Vec::new(); self.mask=Sprite::default(); self.color=Sprite::default(); }
    pub fn glyphs(&mut self,text:&TextSystem) {
        self.mask.resize(text.mask_size() as usize,1,text.clear_mask);
        if text.uploads.iter().any(|u|u.color) || self.color.w>0 {
            self.color.resize(text.color_size() as usize,4,text.clear_color);
        }
        for u in &text.uploads {
            let atlas=if u.color { &mut self.color } else { &mut self.mask };
            atlas.upload(u.x,u.y,u.w,u.h,&u.data);
        }
    }

    pub fn flat(scene:&Scene)->bool { scene.cmds.iter().all(|c|matches!(c,Cmd::Quads{..})) }

    pub fn draw(&mut self,scene:&Scene,w:u32,h:u32) {
        let (w,h)=(w as usize,h as usize);
        self.pixels.resize(w*h,0);
        let bg=rgba(scene.background.premul());
        let quads=&scene.quads; let cmds=&scene.cmds;
        let (images,mask,color)=(&self.images,&self.mask,&self.color);
        // Each scanline is independent; every band still visits quads in the
        // original painter order. Limit worker count so audio has CPU headroom.
        let render_band=|band:&mut [u32],base:usize| {
            band.fill(bg);
            for cmd in cmds {
                let Cmd::Quads{start,end,tex}=*cmd else {continue};
                let sprite=match tex {QuadTex::None=>None,QuadTex::Image(id)=>images.get(&id),
                    QuadTex::GlyphMask=>Some(mask),QuadTex::GlyphColor=>Some(color)};
                for q in &quads[start as usize..end as usize] {
                    draw_quad(band,w,h,base,q,sprite);
                }
            }
        };
        let workers=std::thread::available_parallelism().map(|n|n.get()).unwrap_or(1).min(3);
        if workers>1 && quads.len()>450 && h>=320 && w>0 {
            // Interleave 64-row strips to spread the page's denser areas across workers.
            let mut groups:Vec<Vec<(usize,&mut [u32])>>=(0..workers).map(|_|Vec::new()).collect();
            for (i,band) in self.pixels.chunks_mut(w*64).enumerate() {
                groups[i%workers].push((i*64,band));
            }
            std::thread::scope(|scope| {
                let render=&render_band;
                let mut iter=groups.into_iter();
                let main=iter.next().unwrap();
                for group in iter {
                    scope.spawn(move || {for (base,band) in group {render(band,base);}});
                }
                for (base,band) in main {render(band,base);}
            });
        } else {render_band(&mut self.pixels,0);}
    }

    // Swap red/blue for native BGRA surfaces; presentation is always opaque.
    pub fn output(&mut self,bgra:bool)->&[u8] {
        self.presentation.resize(self.pixels.len(),0);
        for (d,&p) in self.presentation.iter_mut().zip(&self.pixels) {
            *d=0xff000000|if bgra { (p&0x0000ff00)|((p&255)<<16)|((p>>16)&255) } else { p&0xffffff };
        }
        bytemuck::cast_slice(&self.presentation)
    }
}

fn draw_quad(dst:&mut [u32],w:usize,h:usize,base:usize,q:&Quad,sprite:Option<&Sprite>) {
    let [rx,ry,rw,rh]=q.rect;
    if rw<=0.0 || rh<=0.0 { return; }
    let [kind,border,mut clip_radius,feather]=q.params;
    let radius=q.radii.iter().copied().fold(0.0,f32::max);
    let rounded=radius>0.0;
    let shape=rounded || (kind<KIND_IMAGE && (border>0.0 || feather>0.0));
    let pad=if shape {1.0+feather} else {0.0};
    let rotate=kind==KIND_IMAGE && q.grad[0]!=0.0;
    let (sin,cos)=if rotate {q.grad[0].sin_cos()} else {(0.0,1.0)};
    let (ex,ey)=if rotate { ((rw*0.5+pad)*cos.abs()+(rh*0.5+pad)*sin.abs()+1.0,
        (rh*0.5+pad)*cos.abs()+(rw*0.5+pad)*sin.abs()+1.0) } else {(rw*0.5+pad,rh*0.5+pad)};
    let (cx,cy)=(rx+rw*0.5,ry+rh*0.5);
    let x0=bound((cx-ex).max(q.clip[0]),w); let x1=bound((cx+ex).min(q.clip[2]),w);
    let y0=bound((cy-ey).max(q.clip[1]),h).max(base);
    let y1=bound((cy+ey).min(q.clip[3]),h).min(base+dst.len()/w);
    // The outer rounded clip applies only near its boundary; most glyphs,
    // cards and icons are completely inside it and can use the fast span path.
    let [cl,ct,cr,cb]=q.clip;
    if clip_radius>0.0 && cx-ex>=cl+1.0 && cx+ex<=cr-1.0
        && cy-ey>=ct+1.0 && cy+ey<=cb-1.0
        && ((cx-ex>=cl+clip_radius && cx+ex<=cr-clip_radius)
        || (cy-ey>=ct+clip_radius && cy+ey<=cb-clip_radius)) {
        clip_radius=0.0;
    }
    if x1<=x0 || y1<=y0 {return;}
    let color=rgba(q.color);
    let fast_solid=kind==KIND_SOLID && !shape && clip_radius<=0.0;
    if fast_solid {
        for y in y0..y1 {
            let row=&mut dst[(y-base)*w+x0..(y-base)*w+x1];
            if color>>24==255 {row.fill(color);} else {for p in row {over(p,color);}}
        }
        return;
    }
    // Common text path: untransformed atlas masks, no shape or rounded clip.
    if kind == KIND_GLYPH && !shape && clip_radius <= 0.0 {
        if let Some(s)=sprite.filter(|s|s.bpp==1 && s.w>0 && s.h>0) {
            let (u0,v0)=(q.uv[0]*s.w as f32,q.uv[1]*s.h as f32);
            let (du,dv)=((q.uv[2]-q.uv[0])*s.w as f32/rw,(q.uv[3]-q.uv[1])*s.h as f32/rh);
            for y in y0..y1 {
                let sy=((v0+(y as f32+0.5-ry)*dv) as usize).min(s.h-1);
                let atlas=&s.data[sy*s.w..(sy+1)*s.w];
                let row=&mut dst[(y-base)*w+x0..(y-base)*w+x1];
                let mut u=u0+(x0 as f32+0.5-rx)*du;
                for d in row {
                    let a=atlas[(u as usize).min(s.w-1)] as u32;
                    if a!=0 {over(d,mul(color,a));}
                    u+=du;
                }
            }
        }
        return;
    }
    let clip=[q.clip[0],q.clip[1],q.clip[2]-q.clip[0],q.clip[3]-q.clip[1]];
    let (u0,v0,du,dv)=(q.uv[0],q.uv[1],(q.uv[2]-q.uv[0])/rw,(q.uv[3]-q.uv[1])/rh);
    let edge=radius.max(border)+feather+1.0;
    for y in y0..y1 {
        let py=y as f32+0.5;
        // The interior of an opaque or translucent rounded card is just a span.
        let inner=kind==KIND_SOLID && shape && clip_radius<=0.0
            && py>=ry+edge && py<=ry+rh-edge;
        let i0=if inner {bound(rx+edge,w).max(x0).min(x1)} else {x1};
        let i1=if inner {bound(rx+rw-edge,w).max(i0).min(x1)} else {x1};
        if i1>i0 && border==0.0 {
            let row=&mut dst[(y-base)*w+i0..(y-base)*w+i1];
            if color>>24==255 {row.fill(color);} else {for p in row {over(p,color);}}
        }
        for x in (x0..i0).chain(i1..x1) {
            let px=x as f32+0.5;
            let mut coverage=1.0;
            if shape {
                let mut d=sdf(px,py,q.rect,q.radii);
                if border>0.0 {d=(d+border*0.5).abs()-border*0.5;}
                coverage=if feather>0.0 {1.0-smooth((d+feather)/(2.0*feather))} else {(0.5-d).clamp(0.0,1.0)};
            }
            if clip_radius>0.0 {coverage*=(0.5-sdf(px,py,clip,[clip_radius;4])).clamp(0.0,1.0);}
            if coverage<=0.0 {continue;}
            let p=match kind {
                KIND_SOLID=>color,
                KIND_LINEAR=>lerp(q.color,q.color2,ramp(px,py,q.grad)),
                KIND_RADIAL|KIND_RADIAL_EASED=>{
                    let t=(((px-q.grad[0])/q.grad[2].max(0.0001)).powi(2)+((py-q.grad[1])/q.grad[3].max(0.0001)).powi(2)).sqrt().min(1.0);
                    lerp(q.color,q.color2,if kind==KIND_RADIAL_EASED {1.0-smooth(1.0-t)}else{t})
                }
                _=>{
                    let Some(s)=sprite else {continue};
                    let (mut lx,mut ly)=(px-rx,py-ry);
                    if rotate {let (dx,dy)=(px-cx,py-cy);lx=dx*cos+dy*sin+rw*0.5;ly=dy*cos-dx*sin+rh*0.5;
                        coverage*=((rw*0.5-(lx-rw*0.5).abs()).min(rh*0.5-(ly-rh*0.5).abs())+0.5).clamp(0.0,1.0);}
                    let sample=s.sample(u0+lx.clamp(0.0,rw)*du,v0+ly.clamp(0.0,rh)*dv);
                    if kind==KIND_GLYPH {mul(color,sample&255)}
                    else if kind==KIND_GLYPH_SWEEP {mul(lerp(q.color,q.color2,ramp(px,py,q.grad)),sample&255)}
                    else {if kind==KIND_IMAGE_RAMP {coverage*=smooth(ramp(px,py,q.grad))*smooth(ramp(px,py,q.color2));}
                        mul(sample,color>>24)}
                }
            };
            over(&mut dst[(y-base)*w+x],if coverage>=1.0 {p}else{mul(p,byte(coverage))});
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn blend_premultiplied() {
        let mut d=0xff000000; over(&mut d,0x80000080); assert_eq!(d,0xff000080);
        assert_eq!(mul(0xffffffff,128),0x80808080);
        assert_eq!(mul(0x12345678,255),0x12345678);
    }
    #[test] fn solid_clipping() {
        let mut scene=Scene::new(); scene.begin(10.,10.,1.);
        scene.background=super::super::Color::BLACK;
        scene.push_clip(super::super::Rect::new(2.,2.,4.,4.),0.);
        scene.fill(super::super::Rect::new(0.,0.,10.,10.),0.,super::super::Color::WHITE);
        let mut cpu=Software::default();cpu.draw(&scene,10,10);
        assert_eq!(cpu.pixels.iter().filter(|&&p|p==0xffffffff).count(),16);
    }
}
