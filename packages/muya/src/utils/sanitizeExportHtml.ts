import type { UponSanitizeAttributeHook } from 'dompurify';
import { EXPORT_DOMPURIFY_CONFIG } from '../config';
import { addHook, removeHook } from './dompurify';
import { normalizeDriveLink, resolveExportImageSrc } from './fileUrl';
import { sanitize } from './index';

/** Normalize local paths before DOMPurify validates the resulting attributes. */
export function sanitizeExportHtml(html: string, localPreviewLinks = false): string {
    const resolveAttribute: UponSanitizeAttributeHook = (node, data) => {
        if (node.nodeName === 'IMG' && data.attrName === 'src')
            data.attrValue = resolveExportImageSrc(data.attrValue);
        else if (localPreviewLinks && node.nodeName === 'A' && data.attrName === 'href')
            data.attrValue = normalizeDriveLink(data.attrValue);
    };
    // The purifier is shared, so the hook is attached for this call only.
    addHook('uponSanitizeAttribute', resolveAttribute);
    try {
        return sanitize(html, EXPORT_DOMPURIFY_CONFIG, false) as string;
    }
    finally {
        removeHook('uponSanitizeAttribute', resolveAttribute);
    }
}
