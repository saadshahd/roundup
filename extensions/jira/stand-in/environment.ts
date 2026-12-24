const BASE = "https://localhost:8443";

const POINTS = "customfield_10016";

const BOARD = 12;

const SPRINT = 48;

const user = (accountId: string, displayName: string) => ({ self: `${BASE}/rest/api/3/user?accountId=${accountId}`, accountId, accountType: "atlassian", active: true, displayName, timeZone: "Etc/UTC" });

const MO = user("5b10a2844c20165700ede21g", "Mo Stand-In");

const OZ = user("5b10ac8d82e05b22cc7d4ef5", "Oz Other");

const status = (id: string, name: string, category: { id: number; key: string; name: string }) => ({ self: `${BASE}/rest/api/3/status/${id}`, id, name, statusCategory: { self: `${BASE}/rest/api/3/statuscategory/${category.id}`, ...category } });

const NEW = { id: 2, key: "new", name: "To Do" };

const STARTED = { id: 4, key: "indeterminate", name: "In Progress" };

const FINISHED = { id: 3, key: "done", name: "Done" };

const STATUS = { todo: status("10000", "To Do", NEW), progress: status("3", "In Progress", STARTED), review: status("10002", "In Review", STARTED), done: status("10001", "Done", FINISHED) };

const TRANSITIONS = {
	11: { id: "11", name: "Back to To Do", to: STATUS.todo },
	21: { id: "21", name: "Start progress", to: STATUS.progress },
	31: { id: "31", name: "Ask for review", to: STATUS.review },
	41: { id: "41", name: "Finish", to: STATUS.done },
};

type Row = { place: "sprint" | "backlog"; summary: string; status: object; assignee: object | null; points: number | null };

const SPRINT_ROWS: Row[] = [
	{ place: "sprint", summary: "Show the basket total before checkout", status: STATUS.todo, assignee: MO, points: 3 },
	{ place: "sprint", summary: "Retry a payment that timed out", status: STATUS.progress, assignee: MO, points: 5 },
	{ place: "sprint", summary: "Keep the basket after sign-in", status: STATUS.review, assignee: MO, points: 2 },
	{ place: "sprint", summary: "Send the receipt by email", status: STATUS.todo, assignee: null, points: 1 },
	{ place: "sprint", summary: "Move the stock check to its own service", status: STATUS.progress, assignee: OZ, points: 8 },
	{ place: "sprint", summary: "Remove the old coupon page", status: STATUS.done, assignee: MO, points: 1 },
];

const BACKLOG_ROWS = Array.from({ length: 130 }, (_, index): Row => ({ place: "backlog", summary: `Backlog item ${index + 1}`, status: STATUS.todo, assignee: [null, MO, OZ][index % 3] ?? null, points: index % 4 === 0 ? null : (index % 5) + 1 }));

const ISSUES = [...SPRINT_ROWS, ...BACKLOG_ROWS].map(({ place, summary, status, assignee, points }, index) => ({
	place,
	id: `${10101 + index}`,
	key: `SHOP-${index + 1}`,
	fields: { summary, status, assignee, [POINTS]: points, description: `What to do for ${summary}.` },
	comments: [],
}));

const uuid = (index: number) => `00000000-0000-4000-8000-${`${index}`.padStart(12, "0")}`;

type Rule = { target: string; modifier: string; value: string; invert: boolean; operator: string };

type Reply = { statusCode: number; body: string; rules?: Rule[] };

const rule = (target: string, modifier: string, value: string, invert = false, operator = "equals"): Rule => ({ target, modifier, value, invert, operator });

const SAME_KEY = `(filter (dataRaw 'jira' 'issues') (object key=(urlParam 'key')))`;

const MISSING: Reply = { statusCode: 404, body: `{"errorMessages":["Issue does not exist or you do not have permission to see it."],"errors":{}}`, rules: [rule("templating", `{{len ${SAME_KEY}}}`, "0")] };

const ISSUE = `{"id":"{{id}}","self":"${BASE}/rest/api/3/issue/{{id}}","key":"{{key}}","fields":{
	{{#each (split (getVar 'fields') ',')}}{{#unless @first}},{{/unless}}"{{this}}":
		{{setVar 'value' (stringify (array (objectPath ../fields this)))}}{{{substr (getVar 'value') 1 (subtract (len (getVar 'value')) 2)}}}
	{{/each}}
} }`;

const page = (place: Row["place"]) => `
{{setVar 'fields' (queryParam 'fields' 'summary,status,assignee')}}
{{setVar 'all' (filter (dataRaw 'jira' 'issues') (object place='${place}'))}}
{{setVar 'asked' (parseInt (queryParam 'maxResults' '50'))}}
{{#if (gt (getVar 'asked') 50)}}{{setVar 'asked' 50}}{{/if}}
{{setVar 'from' (parseInt (queryParam 'nextPageToken' '0'))}}
{{setVar 'to' (add (getVar 'from') (getVar 'asked'))}}
{
	{{#if (lt (getVar 'to') (len (getVar 'all')))}}"nextPageToken":"{{getVar 'to'}}",{{/if}}
	"issues":[{{#each (slice (getVar 'all') (getVar 'from') (getVar 'to'))}}{{#unless @first}},{{/unless}}${ISSUE}{{/each}}]
}`;

const eachSameKey = (body: string) => `{{#each (dataRaw 'jira' 'issues')}}{{#if (eq key (urlParam 'key'))}}${body}{{/if}}{{/each}}`;

const ADD = `{{#each (bodyRaw 'issues')}}{{setVar 'adding' this}}{{#each (dataRaw 'jira' 'issues')}}{{#if (eq key (getVar 'adding'))}}{{setData 'set' 'jira' (concat 'issues.' @index '.place') 'sprint'}}{{/if}}{{/each}}{{/each}}`;

const MOVE = eachSameKey(`{{setData 'set' 'jira' (concat 'issues.' @index '.fields.status') (dataRaw 'jira' (concat 'transitions.' (body 'transition.id') '.to'))}}`);

const COMMENT = eachSameKey(`{{setVar 'made' (object id=(concat '900' (len comments)) author=(dataRaw 'jira' 'me') body=(bodyRaw 'body') created=(now "yyyy-MM-dd'T'HH:mm:ss.SSS'+0000'"))}}{{setData 'push' 'jira' (concat 'issues.' @index '.comments') (getVar 'made')}}{{{stringify (getVar 'made')}}}`);

const list = (...values: object[]) => JSON.stringify({ maxResults: 50, startAt: 0, total: values.length, isLast: true, values });

const SIGNED_IN = `Basic ${btoa("mo@stand-in.test:stand-in-token")}`;

const SIGN_IN: Reply = { statusCode: 401, body: `{"message":"Client must be authenticated to access this resource.","status-code":401}`, rules: [rule("header", "Authorization", SIGNED_IN, true)] };

const REPLIES: [method: string, endpoint: string, ...replies: Reply[]][] = [
	["all", "*", SIGN_IN],
	["get", "rest/api/3/myself", { statusCode: 200, body: "{{{data 'jira' 'me'}}}" }],
	["get", "rest/api/3/field", { statusCode: 200, body: JSON.stringify([{ id: POINTS, name: "Story point estimate", custom: true }]) }],
	["get", "rest/agile/1.0/board", { statusCode: 200, body: list({ id: BOARD, name: "Shop board", type: "scrum", location: { projectId: 10050, projectKey: "SHOP" } }), rules: [rule("query", "projectKeyOrId", "SHOP")] }, { statusCode: 400, body: `{"errorMessages":["No project could be found with key or id '{{queryParam 'projectKeyOrId'}}'."],"errors":{}}` }],
	["get", `rest/agile/1.0/board/${BOARD}/configuration`, { statusCode: 200, body: JSON.stringify({ id: BOARD, name: "Shop board", estimation: { type: "field", field: { fieldId: POINTS, displayName: "Story point estimate" } } }) }],
	["get", `rest/agile/1.0/board/${BOARD}/sprint`, { statusCode: 200, body: list({ id: SPRINT, state: "active", name: "Shop Sprint 9", startDate: "2026-12-16T12:00:00.000Z", endDate: "2026-12-30T12:00:00.000Z", originBoardId: BOARD }) }],
	["get", `rest/software/1.0/sprint/${SPRINT}/issue`, { statusCode: 200, body: page("sprint") }],
	["get", `rest/software/1.0/board/${BOARD}/backlog`, { statusCode: 200, body: page("backlog") }],
	["post", `rest/agile/1.0/sprint/${SPRINT}/issue`, { statusCode: 204, body: ADD }],
	["get", "rest/api/3/issue/:key/transitions", MISSING, { statusCode: 200, body: JSON.stringify({ transitions: Object.values(TRANSITIONS) }) }],
	["post", "rest/api/3/issue/:key/transitions", MISSING, { statusCode: 400, body: `{"errorMessages":["It seems that you have tried to perform an illegal workflow operation."],"errors":{}}`, rules: [rule("body", "transition.id", "^(11|21|31|41)$", true, "regex")] }, { statusCode: 204, body: MOVE }],
	["get", "rest/api/2/issue/:key", MISSING, { statusCode: 200, body: `{{setVar 'fields' (queryParam 'fields' 'summary,status,assignee,description')}}{{#each ${SAME_KEY}}}${ISSUE}{{/each}}` }],
	["get", "rest/api/2/issue/:key/comment", MISSING, { statusCode: 200, body: `{{#each ${SAME_KEY}}}{"total":{{len comments}},"comments":{{{stringify comments}}} }{{/each}}` }],
	["post", "rest/api/2/issue/:key/comment", MISSING, { statusCode: 201, body: COMMENT }],
];

const routes = REPLIES.map(([method, endpoint, ...replies], at) => ({
	uuid: uuid(at + 1),
	type: "http",
	documentation: "",
	method,
	endpoint,
	responseMode: endpoint === "*" ? "FALLBACK" : null,
	streamingMode: null,
	streamingInterval: 0,
	responses: replies.map(({ statusCode, body, rules = [] }, index) => ({
		uuid: uuid((at + 1) * 100 + index),
		body,
		latency: 0,
		statusCode,
		label: "",
		headers: [{ key: "Content-Type", value: "application/json;charset=UTF-8" }],
		bodyType: "INLINE",
		filePath: "",
		databucketID: "",
		sendFileAsBody: false,
		rules,
		rulesOperator: "AND",
		disableTemplating: false,
		fallbackTo404: false,
		default: index === replies.length - 1,
		crudKey: "id",
		callbacks: [],
	})),
}));

export const environment = {
	uuid: uuid(0),
	lastMigration: 33,
	name: "Jira Cloud stand-in",
	endpointPrefix: "",
	latency: 0,
	port: 8443,
	hostname: "127.0.0.1",
	folders: [],
	routes,
	rootChildren: routes.map((route) => ({ type: "route", uuid: route.uuid })),
	proxyMode: false,
	proxyHost: "",
	proxyRemovePrefix: false,
	tlsOptions: { enabled: true, type: "PEM", pfxPath: "", certPath: "./cert.pem", keyPath: "./key.pem", caPath: "", passphrase: "" },
	cors: false,
	headers: [],
	proxyReqHeaders: [],
	proxyResHeaders: [],
	data: [{ uuid: uuid(9999), id: "jira", name: "jira", documentation: "", value: JSON.stringify({ me: MO, issues: ISSUES, transitions: TRANSITIONS }) }],
	callbacks: [],
};
