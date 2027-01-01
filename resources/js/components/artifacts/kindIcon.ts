import {
    AppWindowIcon,
    CodeXmlIcon,
    FileChartColumnIcon,
    FileTextIcon,
    PenToolIcon,
    SheetIcon,
} from 'lucide-react';
import type { LucideIcon } from 'lucide-react';

import type { Kind } from '@/lib/artifacts';

export const KIND_ICONS: Record<Kind, LucideIcon> = {
    page: FileChartColumnIcon,
    document: FileTextIcon,
    code: CodeXmlIcon,
    drawing: PenToolIcon,
    html: AppWindowIcon,
    sheet: SheetIcon,
};
