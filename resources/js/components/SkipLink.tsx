import { Button } from '@/components/ui/button';

/** Takes someone who uses the keyboard past the sidebar. It only shows while it has the focus. */
export default function SkipLink() {
    return (
        <Button
            variant="outline"
            className="fixed top-2 left-2 z-50 not-focus-visible:sr-only"
            onClick={skip}
        >
            Skip to content
        </Button>
    );
}

function skip() {
    const page = document.querySelector('main');

    if (page) {
        // Only for now, or a click on an empty part of the page would put the focus there too...
        page.tabIndex = -1;
        page.addEventListener('blur', () => page.removeAttribute('tabindex'), { once: true });
        page.focus();
    }
}
