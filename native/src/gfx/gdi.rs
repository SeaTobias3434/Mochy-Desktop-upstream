// CPU bitmap presentation for old Windows GPUs. Window and benchmark use the
// same GDI operation; the benchmark targets a memory DIB rather than a desktop.
use std::ffi::c_void;
type Handle = *mut c_void;

#[repr(C)]
struct BitmapHeader {
    size:u32, width:i32, height:i32, planes:u16, bits:u16, compression:u32,
    image_size:u32, xppm:i32, yppm:i32, colors_used:u32, colors_important:u32,
}
#[repr(C)]
struct BitmapInfo { header:BitmapHeader, colors:[u32;1] }
fn info(w:u32,h:u32)->BitmapInfo {
    BitmapInfo { header:BitmapHeader { size:40,width:w as i32,height:-(h as i32),planes:1,bits:32,
        compression:0,image_size:0,xppm:0,yppm:0,colors_used:0,colors_important:0 },colors:[0] }
}
#[link(name="user32")]
extern "system" { fn GetDC(hwnd:Handle)->Handle; fn ReleaseDC(hwnd:Handle,dc:Handle)->i32; }
#[link(name="gdi32")]
extern "system" {
    fn SetDIBitsToDevice(dc:Handle,x:i32,y:i32,w:u32,h:u32,sx:i32,sy:i32,start:u32,lines:u32,
        pixels:*const c_void,info:*const BitmapInfo,usage:u32)->i32;
    fn CreateCompatibleDC(dc:Handle)->Handle;
    fn CreateDIBSection(dc:Handle,info:*const BitmapInfo,usage:u32,bits:*mut Handle,section:Handle,offset:u32)->Handle;
    fn SelectObject(dc:Handle,object:Handle)->Handle;
    fn DeleteObject(object:Handle)->i32;
    fn DeleteDC(dc:Handle)->i32;
    fn GdiFlush()->i32;
}
fn blit(dc:Handle,w:u32,h:u32,pixels:&[u8])->bool {
    if dc.is_null() || pixels.len()!=w as usize*h as usize*4 {return false;}
    let info=info(w,h);
    // SAFETY: a top-down 32-bit DIB uses exactly the validated byte slice.
    unsafe {
        let count=SetDIBitsToDevice(dc,0,0,w,h,0,0,0,h,pixels.as_ptr().cast(),&info,0);
        count>0 && GdiFlush()!=0
    }
}
pub(crate) fn window(hwnd:Handle,w:u32,h:u32,pixels:&[u8])->bool {
    if hwnd.is_null() {return false;}
    // SAFETY: HWND is obtained from the live winit window on the event thread.
    unsafe {
        let dc=GetDC(hwnd);
        if dc.is_null() {return false;}
        let result=blit(dc,w,h,pixels);
        ReleaseDC(hwnd,dc);
        result
    }
}

pub(crate) struct MemoryTarget { dc:Handle, bitmap:Handle, original:Handle, w:u32,h:u32 }
impl MemoryTarget {
    pub fn new(w:u32,h:u32)->Option<Self> {
        // SAFETY: all GDI handles are owned here until Drop, the created DIB
        // is selected into a private memory DC and unselected before deletion.
        unsafe {
            let dc=CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {return None;}
            let mut pixels=std::ptr::null_mut();
            let bitmap=CreateDIBSection(dc,&info(w,h),0,&mut pixels,std::ptr::null_mut(),0);
            if bitmap.is_null() {DeleteDC(dc);return None;}
            let original=SelectObject(dc,bitmap);
            if original.is_null() || original as isize == -1 {DeleteObject(bitmap);DeleteDC(dc);return None;}
            Some(Self{dc,bitmap,original,w,h})
        }
    }
    pub fn present(&self,pixels:&[u8])->bool {blit(self.dc,self.w,self.h,pixels)}
}
impl Drop for MemoryTarget {
    fn drop(&mut self) {unsafe {SelectObject(self.dc,self.original);DeleteObject(self.bitmap);DeleteDC(self.dc);}}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dib_copy_succeeds() {
        let target=MemoryTarget::new(16,16).expect("memory DC");
        assert!(target.present(&[0x7f;16*16*4]));
    }
}
