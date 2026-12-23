import { SplitIcon } from 'lucide-react';

import Markdown from '@/components/chat/Markdown';
import ToolLine, { ToolStatus, ToolText } from '@/components/chat/ToolLine';
import type { Helper } from '@/lib/types';

/** The parts a nano split off. Unfold one to read what its helper was told, and what it found. */
export default function HelperLines({ helpers }: { helpers: Helper[] }) {
    return helpers.map(({ id, name, task, status, result }) => (
        <ToolLine
            key={id}
            icon={SplitIcon}
            title={`Helper: ${name}`}
            status={<ToolStatus text={status} />}
        >
            <ToolText>{task}</ToolText>
            {result && (
                <div className="max-h-80 overflow-y-auto py-1 text-body">
                    <Markdown text={result} />
                </div>
            )}
        </ToolLine>
    ));
}
