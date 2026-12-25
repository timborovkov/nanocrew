import { reveal } from '@/lib/reveal';
import type { SkillPreview } from '@/lib/types';

/** The files of a skill that don't come along, and why. */
export default function LeftOut({ files }: { files: SkillPreview['left_out'] }) {
    if (files.length === 0) {
        return null;
    }

    return (
        <section aria-label="Left out" className="space-y-1.5">
            <h3 className="text-body font-medium text-muted-foreground">Left out</h3>
            <ul className="space-y-1 text-body-sm">
                {files.map(({ path, reason }) => (
                    <li key={`${path} ${reason}`} className="wrap-anywhere">
                        {reveal(path)} <span className="text-muted-foreground">({reason})</span>
                    </li>
                ))}
            </ul>
        </section>
    );
}
