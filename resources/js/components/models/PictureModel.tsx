import ModelPicker from '@/components/models/ModelPicker';
import { canMakePictures, wherePicturesGo } from '@/lib/picture-models';
import type { Connection } from '@/lib/types';

interface Props {
    model: { connection_id: number | null; name: string } | null;
    connections: Connection[];
}

/** Picks the model that makes pictures, and says who gets what for it. */
export default function PictureModel({ model, connections }: Props) {
    const connection = connections.find(({ id }) => id === model?.connection_id);

    if (!model && !connections.some(canMakePictures)) {
        return (
            <p className="text-body-sm text-muted-foreground">
                None of your connections can make pictures. Connect OpenAI, OpenRouter, Google
                Gemini or xAI below.
            </p>
        );
    }

    return (
        <div className="space-y-3">
            <ModelPicker
                label="Model"
                url="/settings/picture-model"
                groups="pictureGroups"
                connectionId={model?.connection_id ?? null}
                model={model?.name ?? null}
                fallback="None"
            />
            {model &&
                (connection ? (
                    <p className="text-body-sm text-muted-foreground">
                        {wherePicturesGo(connection, model.name)}
                    </p>
                ) : (
                    <p role="alert" className="rounded-xl border px-4 py-3 text-body">
                        The connection for {model.name} is gone, so your nanos can’t make pictures.
                        Pick another model, or none.
                    </p>
                ))}
        </div>
    );
}
