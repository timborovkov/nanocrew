import { useEffect } from 'react';

/** Refuse files dropped outside a `DropZone`, because the browser would leave the page to open them. */
export function useNoStrayDrops(): void {
    useEffect(() => {
        const refuse = (event: DragEvent) => {
            if (!event.defaultPrevented && event.dataTransfer?.types.includes('Files')) {
                event.preventDefault();
                event.dataTransfer.dropEffect = 'none';
            }
        };

        window.addEventListener('dragover', refuse);
        window.addEventListener('drop', refuse);

        return () => {
            window.removeEventListener('dragover', refuse);
            window.removeEventListener('drop', refuse);
        };
    }, []);
}
