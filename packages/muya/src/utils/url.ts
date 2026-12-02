import { isValidAttribute } from './dompurify';
import { normalizeDriveLink } from './fileUrl';

export function sanitizeHyperlink(rawLink: string) {
    // Local links are dispatched by the host. Use a root-relative path on
    // the wrapper so DOMPurify still checks it with its usual URI policy.
    if (typeof rawLink === 'string') {
        const href = normalizeDriveLink(rawLink).replace(/\\/g, '/');
        if (/^file:\/\/\/(?!\/)/i.test(href))
            rawLink = href.slice('file://'.length);
    }
    if (
        rawLink
        && typeof rawLink === 'string'
        && isValidAttribute('a', 'href', rawLink)
    ) {
        return rawLink;
    }

    return '';
}
