import Glyph from '@/components/Glyph';
import type { Face } from '@/lib/types';

interface Props {
    /** Missing once the nano is deleted. */
    face?: Pick<Face, 'glyph' | 'color'>;
    name: string;
    busy?: boolean;
}

/** Whose words these are, where more than one nano can say something. */
export default function Speaker({ face, name, busy }: Props) {
    return (
        <>
            {face && <Glyph seed={face.glyph} color={face.color} className="size-5" busy={busy} />}
            <span className="min-w-0 truncate">{name}</span>
        </>
    );
}
