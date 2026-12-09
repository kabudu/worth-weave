//! Extract visual rows from selectable text using the macOS system framework.
use objc2::{AnyThread, rc::autoreleasepool};
use objc2_foundation::{NSData, NSPoint, NSRect, NSSize};
use objc2_pdf_kit::{PDFDocument, PDFPage};

use super::{Cell, Page, invalid};
use crate::error::Result;

pub(super) fn pages(bytes: &[u8]) -> Result<Vec<Page>> {
    if !bytes.starts_with(b"%PDF-") {
        return Err(invalid("the file is not a PDF"));
    }
    autoreleasepool(|_| {
        let data = NSData::with_bytes(bytes);
        // SAFETY: NSData owns a copy and remains alive for the document's lifetime.
        let document = unsafe { PDFDocument::initWithData(PDFDocument::alloc(), &data) }
            .ok_or_else(|| invalid("the PDF could not be opened"))?;
        // SAFETY: These are read-only getters on a retained PDFDocument.
        let (locked, count) = unsafe { (document.isLocked(), document.pageCount()) };
        if locked || count == 0 || count > 128 {
            return Err(invalid(
                "use an unlocked statement PDF with at most 128 pages",
            ));
        }
        (0..count)
            .map(|index| {
                // SAFETY: The index is below the retained document's page count.
                let page = unsafe { document.pageAtIndex(index) }
                    .ok_or_else(|| invalid("could not read a statement page"))?;
                lines(&page)
            })
            .collect()
    })
}

fn lines(page: &PDFPage) -> Result<Page> {
    // SAFETY: Read-only getter on a retained PDFPage.
    let characters = unsafe { page.numberOfCharacters() };
    if characters == 0 || characters > 40_000 {
        return Err(invalid("unsupported PDF text encoding or page length"));
    }
    let mut boxes: Vec<_> = (0..characters)
        .filter_map(|index| {
            // SAFETY: The index is below the verified page character count.
            let bounds = unsafe { page.characterBoundsAtIndex(index as isize) };
            let valid = bounds.origin.x.is_finite()
                && bounds.origin.y.is_finite()
                && (0.0..=10_000.0).contains(&bounds.size.width)
                && (0.0..=10_000.0).contains(&bounds.size.height);
            (valid && bounds.size.width > 0.0 && bounds.size.height > 0.0).then_some(bounds)
        })
        .collect();
    let midpoint = |bounds: &NSRect| bounds.origin.y + bounds.size.height / 2.0;
    boxes.sort_by(|a, b| midpoint(b).total_cmp(&midpoint(a)));
    let mut result = Vec::new();
    let mut remaining = boxes.as_slice();
    while let Some(top) = remaining.first() {
        let y = midpoint(top);
        let length = remaining.partition_point(|bounds| y - midpoint(bounds) <= 4.5);
        let mut row: Vec<_> = remaining[..length].iter().collect();
        row.sort_by(|a, b| a.origin.x.total_cmp(&b.origin.x));
        remaining = &remaining[length..];

        let mut cells = Vec::new();
        for run in row.chunk_by(|left, right| {
            right.origin.x - left.origin.x - left.size.width.min(7.5) <= 7.5
        }) {
            let Some((first, last)) = run.first().zip(run.last()) else {
                continue;
            };
            let x = first.origin.x - 1.0;
            let right = last.origin.x + last.size.width.min(9.0) + 3.0;
            let rect = NSRect::new(NSPoint::new(x, y - 4.5), NSSize::new(right - x, 8.0));
            // PDFKit's presentation text and character geometry have different whitespace
            // indices. Read each geometrically separated segment as a rectangular selection.
            // SAFETY: This is a read-only selection on a retained page with finite coordinates.
            let text = unsafe {
                page.selectionForRect(rect)
                    .and_then(|selection| selection.string())
            };
            if let Some(text) = text {
                let text = text
                    .to_string()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                if !text.is_empty() {
                    cells.push(Cell {
                        x: first.origin.x,
                        text,
                    });
                }
            }
        }
        if !cells.is_empty() {
            result.push(cells);
        }
    }
    Ok(result)
}
