//! The system print dialog owns printer choice and copy count. We do not
//! change the system default or persist any driver configuration.
use super::*;
use crate::{book::Paper, paper::Layout, raster};
use windows_sys::Win32::{
    Storage::Xps::*,
    System::Memory::{GlobalLock, GlobalSize, GlobalUnlock},
    UI::Controls::Dialogs::*,
};
pub fn info(w: u32, h: u32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    }
}
struct Printer(PRINTDLGW);
impl Drop for Printer {
    fn drop(&mut self) {
        unsafe {
            if !self.0.hDC.is_null() {
                DeleteDC(self.0.hDC);
            }
            for m in [self.0.hDevMode, self.0.hDevNames] {
                if !m.is_null() {
                    GlobalFree(m);
                }
            }
        }
    }
}
fn settings(p: Paper, dlg: &mut PRINTDLGW) {
    unsafe {
        dlg.Flags = PD_RETURNDEFAULT;
        if PrintDlgW(dlg) == 0
            || dlg.hDevMode.is_null()
            || GlobalSize(dlg.hDevMode) < size_of::<DEVMODEW>()
        {
            return;
        }
        let ptr = GlobalLock(dlg.hDevMode).cast::<DEVMODEW>();
        if ptr.is_null() {
            return;
        }
        (*ptr).dmFields |= DM_ORIENTATION | DM_PAPERSIZE;
        (*ptr).Anonymous1.Anonymous1.dmOrientation = if p.landscape {
            DMORIENT_LANDSCAPE as i16
        } else {
            DMORIENT_PORTRAIT as i16
        };
        (*ptr).Anonymous1.Anonymous1.dmPaperSize = match p.size {
            1 => DMPAPER_A5,
            2 => DMPAPER_LETTER,
            _ => DMPAPER_A4,
        } as i16;
        GlobalUnlock(dlg.hDevMode);
    }
}
pub fn send_to_printer(owner: HWND, title: &str, layout: &Layout) -> Result<bool, String> {
    unsafe {
        let mut printer = Printer(PRINTDLGW {
            lStructSize: size_of::<PRINTDLGW>() as u32,
            hwndOwner: owner,
            ..Default::default()
        });
        let dlg = &mut printer.0;
        settings(layout.paper, dlg);
        let count = layout.pages.len() as u16;
        dlg.Flags =
            PD_RETURNDC | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE | PD_DISABLEPRINTTOFILE;
        dlg.nFromPage = 1;
        dlg.nToPage = count;
        dlg.nMinPage = 1;
        dlg.nMaxPage = count;
        dlg.nCopies = 1;
        if PrintDlgW(dlg) == 0 {
            let code = CommDlgExtendedError();
            return if code == 0 {
                Ok(false)
            } else {
                Err(format!("系统打印对话框不可用 ({code})"))
            };
        }
        let dc = dlg.hDC;
        if dc.is_null() {
            return Err("无法获取打印设备。".into());
        }
        let title = wide(title);
        let data = DOCINFOW {
            cbSize: size_of::<DOCINFOW>() as i32,
            lpszDocName: title.as_ptr(),
            ..Default::default()
        };
        if StartDocW(dc, &data) <= 0 {
            return Err("打印作业未启动或已取消。".into());
        }
        let (first, last) = if dlg.Flags & PD_PAGENUMS != 0 {
            (dlg.nFromPage.max(1), dlg.nToPage.min(count))
        } else {
            (1, count)
        };
        let (pw, ph) = layout.paper.dimensions();
        let (w, h) = (
            GetDeviceCaps(dc, HORZRES as i32),
            GetDeviceCaps(dc, VERTRES as i32),
        );
        let scale = (w as f32 / pw).min(h as f32 / ph);
        let (rw, rh) = ((pw * scale) as i32, (ph * scale) as i32);
        for i in first..=last {
            let mut bitmap = match raster::page(
                layout,
                i as usize - 1,
                (pw * 3.).ceil() as u32,
                (ph * 3.).ceil() as u32,
            ) {
                Ok(page) => page,
                Err(e) => {
                    AbortDoc(dc);
                    return Err(e);
                }
            };
            raster::bgra(&mut bitmap);
            if StartPage(dc) <= 0 {
                AbortDoc(dc);
                return Err("无法开始打印该页。".into());
            }
            SetStretchBltMode(dc, HALFTONE);
            let bmi = info(bitmap.width(), bitmap.height());
            if StretchDIBits(
                dc,
                (w - rw) / 2,
                (h - rh) / 2,
                rw,
                rh,
                0,
                0,
                bitmap.width() as i32,
                bitmap.height() as i32,
                bitmap.data().as_ptr().cast(),
                &bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            ) <= 0
                || EndPage(dc) <= 0
            {
                AbortDoc(dc);
                return Err(format!("第 {i} 页未能打印。"));
            }
        }
        if EndDoc(dc) <= 0 {
            return Err("打印作业已取消。".into());
        }
    }
    Ok(true)
}
