import { appendFileSync } from "node:fs";
import { installOpenAiAuthStub } from "../openai-auth-stub.ts";

const callLog = process.env.WD_TEST_FETCH_LOG;
installOpenAiAuthStub((call) => {
	if (callLog !== undefined && callLog !== "") appendFileSync(callLog, `${JSON.stringify(call)}\n`);
});
