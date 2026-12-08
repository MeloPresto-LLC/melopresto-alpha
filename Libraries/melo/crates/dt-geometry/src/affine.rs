// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0
use crate::Vec2;

/// Complete affine map: the same operation applies to centers and contours.
#[derive(Debug,Clone,Copy,PartialEq)]
pub struct Affine2 {pub xx:f64,pub xy:f64,pub yx:f64,pub yy:f64,pub tx:f64,pub ty:f64}
impl Affine2 {
    pub fn between_frames(source:[Vec2;3],destination:[Vec2;3])->Option<Self>{
        if source.iter().chain(&destination).any(|p|!p.x.is_finite()||!p.y.is_finite()){return None;}
        let [a,b,c]=source;let [d,e,f]=destination;
        let ux=b.x-a.x;let uy=b.y-a.y;let vx=c.x-a.x;let vy=c.y-a.y;
        let det=ux*vy-vx*uy;
        if det.abs()<1e-12{return None;}
        let xx=((e.x-d.x)*vy-(f.x-d.x)*uy)/det;
        let xy=(-(e.x-d.x)*vx+(f.x-d.x)*ux)/det;
        let yx=((e.y-d.y)*vy-(f.y-d.y)*uy)/det;
        let yy=(-(e.y-d.y)*vx+(f.y-d.y)*ux)/det;
        Some(Self{xx,xy,yx,yy,tx:d.x-xx*a.x-xy*a.y,ty:d.y-yx*a.x-yy*a.y})
    }
    pub fn apply(self,point:Vec2)->Vec2{Vec2::new(self.xx*point.x+self.xy*point.y+self.tx,self.yx*point.x+self.yy*point.y+self.ty)}
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn complete_affine_map_preserves_edges_under_rotation_and_shear(){
        let source=[Vec2::new(3.,7.),Vec2::new(5.,7.),Vec2::new(3.,10.)];
        let destination=[Vec2::new(-2.,4.),Vec2::new(-2.,8.),Vec2::new(7.,7.)];
        let map=Affine2::between_frames(source,destination).unwrap();
        for(a,b)in source.into_iter().zip(destination){assert_eq!(map.apply(a),b);}
        assert_eq!(map.apply(Vec2::new(5.,10.)),Vec2::new(7.,11.));
        assert!(Affine2::between_frames([Vec2::ZERO;3],destination).is_none());
    }
}
