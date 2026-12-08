import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Alert,
  AlertDescription,
  AlertTitle,
  Button,
  CodeBlock,
  CodeBlockActions,
  CodeBlockContent,
  CodeBlockCopyButton,
  CodeBlockHeader,
  CodeBlockTitle,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
} from "@gears-frontx/ui-kit";

import type { CreatedApiToken } from "@/api/api-tokens-client";
import { formatUtcClock } from "@/lib/format";

function curlExample(origin: string, token: string): string {
  return [
    `curl ${origin}/api/sql/query \\`,
    `  -H "Authorization: Bearer ${token}" \\`,
    '  -H "Content-Type: application/json" \\',
    `  -d '{"sql": "SELECT 1 AS answer"}'`,
  ].join("\n");
}

async function copied(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

export function ApiTokenShown({
  created,
  onDone,
}: {
  created: CreatedApiToken;
  onDone: () => void;
}) {
  const { t } = useTranslation();
  const [copyFailed, setCopyFailed] = useState(false);
  const curl = curlExample(window.location.origin, created.token);

  const copyAndClose = async () => {
    if (await copied(created.token)) {
      onDone();
      return;
    }
    setCopyFailed(true);
  };

  return (
    <>
      <DialogHeader>
        <DialogTitle>{t("api_tokens.shown.title")}</DialogTitle>
        <DialogDescription>
          {t("api_tokens.shown.description", {
            label: created.label,
            date: formatUtcClock(created.expires_at, "d MMM yyyy"),
          })}
        </DialogDescription>
      </DialogHeader>
      <div className="flex flex-col gap-3 text-sm">
        <Alert className="border-warning">
          <AlertTitle>{t("api_tokens.shown.once_title")}</AlertTitle>
          <AlertDescription>{t("api_tokens.shown.once_body")}</AlertDescription>
        </Alert>
        <Input
          readOnly
          aria-label={t("api_tokens.shown.token")}
          value={created.token}
          className="font-mono text-xs"
          onFocus={(event) => event.target.select()}
        />
        {copyFailed ? (
          <span role="alert" className="text-xs text-destructive">
            {t("api_tokens.shown.copy_failed")}
          </span>
        ) : null}
        <CodeBlock size="sm">
          <CodeBlockHeader>
            <CodeBlockTitle>{t("api_tokens.shown.try_it")}</CodeBlockTitle>
            <CodeBlockActions>
              <CodeBlockCopyButton value={curl} />
            </CodeBlockActions>
          </CodeBlockHeader>
          <CodeBlockContent wrap>{curl}</CodeBlockContent>
        </CodeBlock>
      </div>
      <DialogFooter>
        <Button variant="outline" onClick={onDone}>
          {t("api_tokens.shown.done")}
        </Button>
        <Button onClick={() => void copyAndClose()}>
          {t("api_tokens.shown.copy_and_close")}
        </Button>
      </DialogFooter>
    </>
  );
}
