//! A small OOXML writer for the supported Markdown vocabulary. Text, table
//! cells and heading levels remain editable. Drawings are embedded PNGs.
use crate::{
    art::{Art, xml},
    book::{self, Align, Block, Book, Face, MM, Paper, Paragraph, Span},
};
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    io::{Cursor, Write},
};
use zip::{ZipWriter, write::SimpleFileOptions};
const HEADER: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const P: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const PIC: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
fn twips(pt: f32) -> u32 {
    (pt * 20.).round() as u32
}
struct Word {
    paper: Paper,
    files: Vec<(String, Vec<u8>)>,
    document: String,
    rels: String,
    ids: BTreeMap<String, usize>,
    drawn: usize,
    links: usize,
    bookmarks: std::collections::BTreeSet<usize>,
}
impl Word {
    fn para(&mut self, p: &Paragraph, col: Option<f32>, header: bool) -> Result<(), String> {
        let out = &mut self.document;
        let _ = write!(out, r#"<w:p><w:pPr>"#);
        if p.heading > 0 {
            let _ = write!(out, r#"<w:pStyle w:val="Heading{}"/>"#, p.heading);
        }
        if p.code {
            out.push_str(r#"<w:pStyle w:val="Code"/>"#);
        }
        if let Some(c) = p.quote {
            let _ = write!(
                out,
                r#"<w:pBdr><w:left w:val="single" w:sz="16" w:space="7" w:color="{c:06X}"/></w:pBdr>"#
            );
        }
        if p.bullet || col.is_some() {
            out.push_str(
                r#"<w:spacing w:before="40" w:after="40" w:line="300" w:lineRule="auto"/>"#,
            );
        }
        let left = p.indent * 320
            + if p.quote.is_some() { 280 } else { 0 }
            + if p.bullet { 300 } else { 0 };
        if left > 0 {
            let hanging = if p.bullet { 300 } else { 0 };
            let _ = write!(out, r#"<w:ind w:left="{left}" w:hanging="{hanging}"/>"#);
        }
        let align = match p.align {
            Align::Left => "left",
            Align::Center => "center",
            Align::Right => "right",
        };
        let _ = write!(out, r#"<w:jc w:val="{align}"/></w:pPr>"#);
        let mut opened = Vec::new();
        for key in std::iter::once(&p.anchor).chain(&p.aliases) {
            if let Some(&id) = self.ids.get(key)
                && self.bookmarks.insert(id)
            {
                let _ = write!(
                    out,
                    r#"<w:bookmarkStart w:id="{id}" w:name="Inkdown_{id}"/>"#
                );
                opened.push(id);
            }
        }
        for span in &p.spans {
            match span {
                Span::Text(s, face) => self.text(s, face, header, col.is_some(), p.code),
                Span::Image(img, alt, preferred, inline) => {
                    self.picture(img, alt, *preferred, *inline, col)?
                }
            }
        }
        for id in opened.into_iter().rev() {
            let _ = write!(self.document, r#"<w:bookmarkEnd w:id="{id}"/>"#);
        }
        self.document.push_str("</w:p>");
        Ok(())
    }
    fn text(&mut self, value: &str, face: &Face, header: bool, cell: bool, block_code: bool) {
        let s = &mut self.document;
        let mut linked = false;
        if let Some(url) = face.href.as_deref().filter(|url| book::safe_link(url)) {
            if let Some(key) = url.strip_prefix('#') {
                if let Some(id) = self.ids.get(key) {
                    let _ = write!(s, r#"<w:hyperlink w:anchor="Inkdown_{id}" w:history="1">"#);
                    linked = true;
                }
            } else {
                self.links += 1;
                let id = self.links;
                let _ = write!(
                    self.rels,
                    r#"<Relationship Id="Link{id}" Type="{R}/hyperlink" Target="{}" TargetMode="External"/>"#,
                    xml(url)
                );
                let _ = write!(s, r#"<w:hyperlink r:id="Link{id}" w:history="1">"#);
                linked = true;
            }
        }
        s.push_str("<w:r><w:rPr>");
        if face.code {
            s.push_str(
                r#"<w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:eastAsia="Microsoft YaHei"/>"#,
            );
        }
        if face.bold || header {
            s.push_str("<w:b/>");
        }
        if face.italic {
            s.push_str("<w:i/>");
        }
        if face.strike {
            s.push_str("<w:strike/>");
        }
        if let Some(c) = face.color.or_else(|| linked.then_some(0x3755b8)) {
            let _ = write!(s, r#"<w:color w:val="{c:06X}"/>"#);
        }
        if cell || face.code {
            let sz = (self.paper.font * 1.8).round() as i32;
            let _ = write!(s, r#"<w:sz w:val="{sz}"/>"#);
        }
        if face.mark {
            s.push_str(r#"<w:highlight w:val="yellow"/>"#);
        }
        if face.underline || linked {
            s.push_str(r#"<w:u w:val="single"/>"#);
        }
        if face.code && !block_code {
            s.push_str(r#"<w:shd w:val="clear" w:fill="F0F3FA"/>"#);
        }
        if face.shift != 0 {
            let _ = write!(
                s,
                r#"<w:vertAlign w:val="{}"/>"#,
                if face.shift > 0 {
                    "superscript"
                } else {
                    "subscript"
                }
            );
        }
        s.push_str("</w:rPr>");
        for (i, line) in value.split('\n').enumerate() {
            if i > 0 {
                s.push_str("<w:br/>");
            }
            for (j, part) in line.split('\t').enumerate() {
                if j > 0 {
                    s.push_str("<w:tab/>");
                }
                let _ = write!(s, r#"<w:t xml:space="preserve">{}</w:t>"#, xml(part));
            }
        }
        s.push_str("</w:r>");
        if linked {
            s.push_str("</w:hyperlink>");
        }
    }
    fn picture(
        &mut self,
        img: &Art,
        alt: &str,
        preferred: Option<f32>,
        inline: bool,
        col: Option<f32>,
    ) -> Result<(), String> {
        self.drawn += 1;
        let id = self.drawn;
        self.files
            .push((format!("word/media/image{id}.png"), book::png(img)?));
        let _ = write!(
            self.rels,
            r#"<Relationship Id="Art{id}" Type="{R}/image" Target="media/image{id}.png"/>"#
        );
        let [l, t, r, b] = self.paper.bounds();
        let natural = preferred.unwrap_or(img.w as f32)
            * 0.75
            * if inline { self.paper.font / 12. } else { 1. };
        let w = natural
            .min(col.unwrap_or(r - l - 1.))
            .min((b - t) * 0.74 * img.w as f32 / img.h as f32);
        let (cx, cy) = (
            (w * 12700.) as u32,
            (w * img.h as f32 / img.w as f32 * 12700.) as u32,
        );
        let alt = xml(alt);
        let _ = write!(
            self.document,
            r#"<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{id}" name="Image {id}" descr="{alt}"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr><a:graphic><a:graphicData uri="{PIC}"><pic:pic><pic:nvPicPr><pic:cNvPr id="{id}" name="image{id}.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="Art{id}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
        );
        Ok(())
    }
    fn table(&mut self, rows: &[Vec<Paragraph>]) -> Result<(), String> {
        let n = rows.iter().map(Vec::len).max().unwrap_or(0);
        if n == 0 {
            return Ok(());
        }
        if n > 63 {
            return Err("Word 表格最多支持 63 列。请拆分宽表后再导出。".into());
        }
        let [l, _, r, _] = self.paper.bounds();
        let total = twips(r - l);
        let col = total / n as u32;
        let s = &mut self.document;
        let _ = write!(
            s,
            r#"<w:tbl><w:tblPr><w:tblW w:w="{total}" w:type="dxa"/><w:tblBorders>"#
        );
        for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
            let _ = write!(s, r#"<w:{side} w:val="single" w:sz="5" w:color="CAD3E1"/>"#);
        }
        s.push_str(r#"</w:tblBorders><w:tblLayout w:type="fixed"/><w:tblCellMar><w:top w:w="55" w:type="dxa"/><w:left w:w="90" w:type="dxa"/><w:bottom w:w="55" w:type="dxa"/><w:right w:w="90" w:type="dxa"/></w:tblCellMar></w:tblPr><w:tblGrid>"#);
        for _ in 0..n {
            let _ = write!(s, r#"<w:gridCol w:w="{col}"/>"#);
        }
        s.push_str("</w:tblGrid>");
        for (i, row) in rows.iter().enumerate() {
            self.document.push_str("<w:tr>");
            if i == 0 {
                self.document.push_str("<w:trPr><w:tblHeader/></w:trPr>");
            }
            for cell in row {
                let _ = write!(
                    self.document,
                    r#"<w:tc><w:tcPr><w:tcW w:w="{col}" w:type="dxa"/>"#
                );
                if i == 0 {
                    self.document
                        .push_str(r#"<w:shd w:val="clear" w:fill="ECF1F9"/>"#);
                }
                self.document.push_str("</w:tcPr>");
                self.para(cell, Some((col as f32 / 20. - 10.).max(5.)), i == 0)?;
                self.document.push_str("</w:tc>");
            }
            self.document.push_str("</w:tr>");
        }
        self.document.push_str("</w:tbl>");
        Ok(())
    }
}

fn styles(paper: Paper) -> String {
    let sz = (paper.font * 2.).round() as u32;
    let mut s = format!(
        r#"{HEADER}<w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Segoe UI" w:hAnsi="Segoe UI" w:eastAsia="Microsoft YaHei"/><w:color w:val="242B3E"/><w:sz w:val="{sz}"/><w:szCs w:val="{sz}"/><w:lang w:val="en-US" w:eastAsia="zh-CN"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/><w:pPr><w:widowControl/><w:spacing w:after="115" w:line="330" w:lineRule="auto"/></w:pPr></w:style>"#
    );
    for i in 1..=6 {
        let lvl = i - 1;
        let half = (sz as f32
            * Paragraph {
                heading: i,
                ..Default::default()
            }
            .scale())
        .round() as u32;
        let _ = write!(
            s,
            r#"<w:style w:type="paragraph" w:styleId="Heading{i}"><w:name w:val="heading {i}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:keepLines/>"#
        );
        if i < 3 {
            s.push_str(r#"<w:pBdr><w:bottom w:val="single" w:sz="6" w:space="4" w:color="D9DFE9"/></w:pBdr>"#);
        }
        let _ = write!(
            s,
            r#"<w:spacing w:before="245" w:after="155" w:line="290" w:lineRule="auto"/><w:outlineLvl w:val="{lvl}"/></w:pPr><w:rPr><w:b/><w:color w:val="182438"/><w:sz w:val="{half}"/></w:rPr></w:style>"#
        );
    }
    s.push_str(r#"<w:style w:type="paragraph" w:styleId="Code"><w:name w:val="Code"/><w:basedOn w:val="Normal"/><w:pPr><w:shd w:val="clear" w:fill="F2F5F9"/><w:spacing w:before="95" w:after="145" w:line="275" w:lineRule="auto"/><w:ind w:left="135" w:right="135"/></w:pPr></w:style></w:styles>"#);
    s
}
pub fn write(book: &Book, paper: Paper) -> Result<Vec<u8>, String> {
    let mut ids = BTreeMap::new();
    for block in &book.blocks {
        if let Block::Para(p) = block {
            for key in std::iter::once(&p.anchor)
                .chain(&p.aliases)
                .filter(|s| !s.is_empty())
            {
                let n = ids.len() + 1;
                ids.entry(key.clone()).or_insert(n);
            }
        }
    }
    let mut word = Word {
        paper,
        ids,
        drawn: 0,
        links: 0,
        files: vec![],
        bookmarks: Default::default(),
        rels: format!(
            r#"{HEADER}<Relationships xmlns="{P}"><Relationship Id="Style" Type="{R}/styles" Target="styles.xml"/>"#
        ),
        document: format!(
            r#"{HEADER}<w:document xmlns:w="{W}" xmlns:r="{R}" xmlns:wp="{WP}" xmlns:a="{A}" xmlns:pic="{PIC}"><w:body>"#
        ),
    };
    for block in &book.blocks {
        match block{
            Block::Para(p)=>word.para(p,None,false)?,
            Block::Table(rows)=>word.table(rows)?,
            Block::Rule=>word.document.push_str(r#"<w:p><w:pPr><w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="D4DBEA"/></w:pBdr></w:pPr></w:p>"#),
        }
    }
    word.document.push_str("<w:sectPr>");
    let mut types = format!(
        r#"{HEADER}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>"#
    );
    if paper.numbers {
        word.document
            .push_str(r#"<w:footerReference w:type="default" r:id="Footer"/>"#);
        let _ = write!(
            word.rels,
            r#"<Relationship Id="Footer" Type="{R}/footer" Target="footer1.xml"/>"#
        );
        types.push_str(r#"<Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/>"#);
        word.files.push(("word/footer1.xml".into(),format!(r#"{HEADER}<w:ftr xmlns:w="{W}"><w:p><w:pPr><w:spacing w:before="0" w:after="0"/><w:jc w:val="center"/></w:pPr><w:fldSimple w:instr=" PAGE "><w:r><w:rPr><w:color w:val="57647A"/><w:sz w:val="18"/></w:rPr><w:t>1</w:t></w:r></w:fldSimple></w:p></w:ftr>"#).into_bytes()));
    }
    let (w, h) = paper.dimensions();
    let (w, h) = (twips(w), twips(h));
    let [top, right, bottom, left] = paper.margins.map(|m| twips(m * MM));
    let bottom = if paper.numbers {
        bottom.max(520)
    } else {
        bottom
    };
    let orient = if paper.landscape {
        "landscape"
    } else {
        "portrait"
    };
    let _ = write!(
        word.document,
        r#"<w:pgSz w:w="{w}" w:h="{h}" w:orient="{orient}"/><w:pgMar w:top="{top}" w:right="{right}" w:bottom="{bottom}" w:left="{left}" w:header="190" w:footer="180" w:gutter="0"/></w:sectPr></w:body></w:document>"#
    );
    types.push_str("</Types>");
    word.rels.push_str("</Relationships>");
    let root = format!(
        r#"{HEADER}<Relationships xmlns="{P}"><Relationship Id="Document" Type="{R}/officeDocument" Target="word/document.xml"/></Relationships>"#
    );
    for (name, content) in [
        ("[Content_Types].xml", types),
        ("_rels/.rels", root),
        ("word/document.xml", word.document),
        ("word/_rels/document.xml.rels", word.rels),
        ("word/styles.xml", styles(paper)),
    ] {
        let mut b = content;
        b.retain(|ch| ch >= ' ' || matches!(ch, '\t' | '\n' | '\r'));
        word.files.push((name.into(), b.into_bytes()));
    }
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in word.files {
        zip.start_file(
            name,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
        )
        .map_err(|e| e.to_string())?;
        zip.write_all(&data).map_err(|e| e.to_string())?;
    }
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}
