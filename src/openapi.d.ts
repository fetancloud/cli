export interface paths {
	"/applications": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		/**
		 * List applications
		 * @description Applications in a team, newest first. Filter by name with search or by status; pass the returned cursor to get the next page.
		 */
		get: operations["applications.list"];
		put?: never;
		/**
		 * Create an application
		 * @description Create an application from a Git repository or image and start its first deployment. Returns its id; follow the build with the deployments and logs endpoints.
		 */
		post: operations["applications.create"];
		delete?: never;
		options?: never;
		head?: never;
		patch?: never;
		trace?: never;
	};
	"/applications/{id}": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		/** Get an application */
		get: operations["applications.get"];
		put?: never;
		post?: never;
		delete?: never;
		options?: never;
		head?: never;
		/** Update an application */
		patch: operations["applications.update"];
		trace?: never;
	};
	"/uploads": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		get?: never;
		put?: never;
		/**
		 * Create a source upload
		 * @description Returns a presigned URL for uploading a .zip of local source. Name the returned object in an application's source.
		 */
		post: operations["applications.archiveUpload"];
		delete?: never;
		options?: never;
		head?: never;
		patch?: never;
		trace?: never;
	};
	"/applications/{id}/pause": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		get?: never;
		put?: never;
		/** Pause an application */
		post: operations["applications.pause"];
		delete?: never;
		options?: never;
		head?: never;
		patch?: never;
		trace?: never;
	};
	"/applications/{id}/resume": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		get?: never;
		put?: never;
		/** Resume an application */
		post: operations["applications.resume"];
		delete?: never;
		options?: never;
		head?: never;
		patch?: never;
		trace?: never;
	};
	"/applications/{id}/logs": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		/**
		 * Query logs
		 * @description Search an application's logs. For build output pass source build and buildId (the build.id of a deployment); runtime is the running app, cron is scheduled jobs. since and until are ISO 8601 times; pass the returned cursor to page.
		 */
		get: operations["applications.logs.query"];
		put?: never;
		post?: never;
		delete?: never;
		options?: never;
		head?: never;
		patch?: never;
		trace?: never;
	};
	"/applications/{resourceId}/deployments": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		/**
		 * List deployments
		 * @description Deployments for an application, newest first. Filter by status or branch; pass the returned cursor to get the next page.
		 */
		get: operations["applications.deployments.list"];
		put?: never;
		/**
		 * Deploy an application
		 * @description Deploy an application. Without commitSha or image it deploys the head of its branch or its image's configured tag. Returns the deployment; follow it with the deployment endpoint and read its build logs using its build.id.
		 */
		post: operations["applications.deployments.create"];
		delete?: never;
		options?: never;
		head?: never;
		patch?: never;
		trace?: never;
	};
	"/deployments/{deploymentId}": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		/**
		 * Get a deployment
		 * @description One deployment with its status, commit, build and timing. Poll this to follow a deployment until it finishes.
		 */
		get: operations["applications.deployments.get"];
		put?: never;
		post?: never;
		delete?: never;
		options?: never;
		head?: never;
		patch?: never;
		trace?: never;
	};
	"/deployments/{deploymentId}/rollback": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		get?: never;
		put?: never;
		/** Roll back a deployment */
		post: operations["applications.deployments.rollback"];
		delete?: never;
		options?: never;
		head?: never;
		patch?: never;
		trace?: never;
	};
	"/deployments/{deploymentId}/cancel": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		get?: never;
		put?: never;
		/** Cancel a deployment */
		post: operations["applications.deployments.cancel"];
		delete?: never;
		options?: never;
		head?: never;
		patch?: never;
		trace?: never;
	};
	"/applications/{resourceId}/domains": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		/** List domains */
		get: operations["applications.domains.list"];
		put?: never;
		/**
		 * Add a domain
		 * @description Attach a custom domain to an application. Once its DNS records are in place, verify it.
		 */
		post: operations["applications.domains.add"];
		delete?: never;
		options?: never;
		head?: never;
		patch?: never;
		trace?: never;
	};
	"/applications/{resourceId}/domains/{domainId}/verify": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		get?: never;
		put?: never;
		/**
		 * Verify a domain
		 * @description Check a domain's DNS records and issue its certificate when they're correct.
		 */
		post: operations["applications.domains.verify"];
		delete?: never;
		options?: never;
		head?: never;
		patch?: never;
		trace?: never;
	};
	"/databases": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		/** List databases */
		get: operations["databases.list"];
		put?: never;
		/** Create a database */
		post: operations["databases.create"];
		delete?: never;
		options?: never;
		head?: never;
		patch?: never;
		trace?: never;
	};
	"/databases/{databaseId}": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		/**
		 * Get a database
		 * @description One database with its engine, version, size and status. Connection credentials are not included.
		 */
		get: operations["databases.get"];
		put?: never;
		post?: never;
		delete?: never;
		options?: never;
		head?: never;
		patch?: never;
		trace?: never;
	};
	"/organizations": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		/** List your organizations and teams */
		get: operations["organizations.list"];
		put?: never;
		post?: never;
		delete?: never;
		options?: never;
		head?: never;
		patch?: never;
		trace?: never;
	};
	"/regions": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		/**
		 * List regions
		 * @description Regions you can run applications and databases in. Pass a region's id as regionId when creating one.
		 */
		get: operations["regions.list"];
		put?: never;
		post?: never;
		delete?: never;
		options?: never;
		head?: never;
		patch?: never;
		trace?: never;
	};
	"/variables": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		/**
		 * List variables
		 * @description Environment variables in a team. Sensitive values are never returned.
		 */
		get: operations["variables.list"];
		put?: never;
		/**
		 * Set a variable
		 * @description Create or replace a team variable. Pass resourceId to link it to an application; the change applies on its next deployment.
		 */
		post: operations["variables.set"];
		delete?: never;
		options?: never;
		head?: never;
		patch?: never;
		trace?: never;
	};
	"/applications/{resourceId}/variables": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		/**
		 * List application variables
		 * @description Environment variables linked to one application. Sensitive values are never returned.
		 */
		get: operations["variables.listForApplication"];
		put?: never;
		post?: never;
		delete?: never;
		options?: never;
		head?: never;
		patch?: never;
		trace?: never;
	};
	"/variables/{id}": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		get?: never;
		put?: never;
		post?: never;
		delete?: never;
		options?: never;
		head?: never;
		/** Update a variable */
		patch: operations["variables.update"];
		trace?: never;
	};
}
export type webhooks = Record<string, never>;
export interface components {
	schemas: never;
	responses: never;
	parameters: never;
	requestBodies: never;
	headers: never;
	pathItems: never;
}
export type $defs = Record<string, never>;
export interface operations {
	"applications.list": {
		parameters: {
			query?: {
				limit?: number;
				cursor?: string;
				search?: string;
				status?:
					| (
							| "provisioning"
							| "active"
							| "deleting"
							| "pending"
							| "running"
							| "sleeping"
							| "paused"
							| "failed"
					  )
					| "live";
				order?: "created" | "activity";
			};
			header?: never;
			path?: never;
			cookie?: never;
		};
		requestBody?: never;
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"applications.create": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		requestBody: {
			content: {
				"application/json": {
					regionId: string;
					name: string;
					/** @enum {string} */
					type: "service" | "worker";
					source:
						| {
								/** @constant */
								type: "git";
								/** @enum {string} */
								provider: "github" | "gitlab";
								installation_id: string;
								repository: string;
								branch: string;
								root_dir: string;
								auto_deploy: boolean;
								watch_paths: string[];
								build: {
									command: string;
									/**
									 * @default {
									 *       "type": "fetanpack"
									 *     }
									 */
									builder?:
										| {
												/** @constant */
												type: "fetanpack";
										  }
										| {
												/** @constant */
												type: "dockerfile";
												path: string;
										  };
								};
						  }
						| {
								/** @constant */
								type: "archive";
								object: string;
								filename: string;
								root_dir: string;
								build: {
									command: string;
									/**
									 * @default {
									 *       "type": "fetanpack"
									 *     }
									 */
									builder?:
										| {
												/** @constant */
												type: "fetanpack";
										  }
										| {
												/** @constant */
												type: "dockerfile";
												path: string;
										  };
								};
						  }
						| {
								/** @constant */
								type: "image";
								image: string;
								tag: string;
								credential_id?: string;
						  };
					releaseCommand?: string;
					trigger?:
						| {
								/** @constant */
								type: "always";
						  }
						| {
								/** @constant */
								type: "schedule";
						  }
						| {
								/** @constant */
								type: "event";
								database_id: string;
								/** @enum {string} */
								mode: "list" | "pubsub";
								key: string;
								concurrency: number;
								idle_minutes: number;
						  };
					/** @default [] */
					variables?: {
						key: string;
						value: string;
						secret: boolean;
						previews: boolean;
					}[];
					/** @default [] */
					connections?: {
						targetId: string;
						prefix: string;
					}[];
					subdomain?: string;
					workload: {
						size:
							| (
									| "nano"
									| "micro"
									| "small"
									| "medium"
									| "large"
									| "xlarge"
									| "2xlarge"
							  )
							| {
									vcpu: number;
									memory_mb: number;
							  };
						spec: {
							command: string[];
							ports: {
								port: number;
								/** @enum {string} */
								protocol: "http" | "tcp";
							}[];
							health?:
								| {
										/** @constant */
										type: "http";
										port: number;
										/** Format: starts_with */
										path: string;
								  }
								| {
										/** @constant */
										type: "tcp";
										port: number;
								  };
							restart:
								| {
										/** @constant */
										policy: "always";
								  }
								| {
										/** @constant */
										policy: "never";
								  }
								| {
										/** @constant */
										policy: "on_failure";
										max_retries: number;
								  };
						};
						scale: (
							| {
									/** @constant */
									type: "http";
									target_concurrency: number;
							  }
							| {
									/** @constant */
									type: "cpu";
									target_utilization: number;
							  }
							| {
									/** @constant */
									type: "memory";
									target_utilization: number;
							  }
							| {
									/** @constant */
									type: "cron";
									timezone: string;
									start: string;
									end: string;
									replicas: number;
							  }
							| {
									/** @constant */
									type: "redis_list";
									database_id: string;
									key: string;
									target_length: number;
							  }
						)[];
						minReplicas: number;
						maxReplicas: number;
					};
				};
			};
		};
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"applications.get": {
		parameters: {
			query?: never;
			header?: never;
			path: {
				id: string;
			};
			cookie?: never;
		};
		requestBody?: never;
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"applications.update": {
		parameters: {
			query?: never;
			header?: never;
			path: {
				id: string;
			};
			cookie?: never;
		};
		requestBody: {
			content: {
				"application/json": {
					name?: string;
					source?:
						| {
								/** @constant */
								type: "git";
								/** @enum {string} */
								provider: "github" | "gitlab";
								installation_id: string;
								repository: string;
								branch: string;
								root_dir: string;
								auto_deploy: boolean;
								watch_paths: string[];
								build: {
									command: string;
									/**
									 * @default {
									 *       "type": "fetanpack"
									 *     }
									 */
									builder?:
										| {
												/** @constant */
												type: "fetanpack";
										  }
										| {
												/** @constant */
												type: "dockerfile";
												path: string;
										  };
								};
						  }
						| {
								/** @constant */
								type: "archive";
								object: string;
								filename: string;
								root_dir: string;
								build: {
									command: string;
									/**
									 * @default {
									 *       "type": "fetanpack"
									 *     }
									 */
									builder?:
										| {
												/** @constant */
												type: "fetanpack";
										  }
										| {
												/** @constant */
												type: "dockerfile";
												path: string;
										  };
								};
						  }
						| {
								/** @constant */
								type: "image";
								image: string;
								tag: string;
								credential_id?: string;
						  };
					runtime?: string | null;
					releaseCommand?: string | null;
					previews?: {
						enabled: boolean;
						comment_on_pr: boolean;
						sleep_after_hours: number;
					};
					trigger?:
						| (
								| {
										/** @constant */
										type: "always";
								  }
								| {
										/** @constant */
										type: "schedule";
								  }
								| {
										/** @constant */
										type: "event";
										database_id: string;
										/** @enum {string} */
										mode: "list" | "pubsub";
										key: string;
										concurrency: number;
										idle_minutes: number;
								  }
						  )
						| null;
					favicon?: string | null;
					startCommand?: string[];
					autoRollback?: boolean;
					health?:
						| (
								| {
										/** @constant */
										type: "http";
										port: number;
										/** Format: starts_with */
										path: string;
								  }
								| {
										/** @constant */
										type: "tcp";
										port: number;
								  }
						  )
						| null;
					ports?: {
						port: number;
						/** @enum {string} */
						protocol: "http" | "tcp";
					}[];
					deploy: boolean;
				};
			};
		};
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"applications.archiveUpload": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		requestBody: {
			content: {
				"application/json": {
					regionId: string;
					filename: string;
					size: number;
				};
			};
		};
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"applications.pause": {
		parameters: {
			query?: never;
			header?: never;
			path: {
				id: string;
			};
			cookie?: never;
		};
		requestBody?: never;
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"applications.resume": {
		parameters: {
			query?: never;
			header?: never;
			path: {
				id: string;
			};
			cookie?: never;
		};
		requestBody?: never;
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"applications.logs.query": {
		parameters: {
			query?: {
				environmentId?: string;
				deploymentId?: string;
				buildId?: string;
				jobRunId?: string;
				instance?: string;
				stream?: "stdout" | "stderr";
				source?: "runtime" | "build" | "cron";
				level?: "debug" | "info" | "warn" | "error";
				since?: unknown;
				until?: unknown;
				search?: string;
				limit?: number;
				order?: "forward" | "backward";
				cursor?: unknown;
			};
			header?: never;
			path: {
				id: string;
			};
			cookie?: never;
		};
		requestBody?: never;
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"applications.deployments.list": {
		parameters: {
			query?: {
				limit?: number;
				cursor?: string;
				environmentId?: string;
				search?: string;
				status?:
					| "queued"
					| "building"
					| "deploying"
					| "live"
					| "failed"
					| "canceled"
					| "superseded";
				branch?: string;
			};
			header?: never;
			path: {
				resourceId: string;
			};
			cookie?: never;
		};
		requestBody?: never;
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"applications.deployments.create": {
		parameters: {
			query?: never;
			header?: never;
			path: {
				resourceId: string;
			};
			cookie?: never;
		};
		requestBody: {
			content: {
				"application/json": {
					environmentId?: string;
					image?: string;
					commitSha?: string;
					commitMessage?: string;
					commitBranch?: string;
					/** @default true */
					useCache?: boolean;
				};
			};
		};
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"applications.deployments.get": {
		parameters: {
			query?: never;
			header?: never;
			path: {
				deploymentId: string;
			};
			cookie?: never;
		};
		requestBody?: never;
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"applications.deployments.rollback": {
		parameters: {
			query?: never;
			header?: never;
			path: {
				deploymentId: string;
			};
			cookie?: never;
		};
		requestBody?: never;
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"applications.deployments.cancel": {
		parameters: {
			query?: never;
			header?: never;
			path: {
				deploymentId: string;
			};
			cookie?: never;
		};
		requestBody?: never;
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"applications.domains.list": {
		parameters: {
			query?: {
				environmentId?: string;
			};
			header?: never;
			path: {
				resourceId: string;
			};
			cookie?: never;
		};
		requestBody?: never;
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"applications.domains.add": {
		parameters: {
			query?: never;
			header?: never;
			path: {
				resourceId: string;
			};
			cookie?: never;
		};
		requestBody: {
			content: {
				"application/json": {
					environmentId?: string;
					hostname: string;
					port?: number;
				};
			};
		};
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"applications.domains.verify": {
		parameters: {
			query?: never;
			header?: never;
			path: {
				resourceId: string;
				domainId: string;
			};
			cookie?: never;
		};
		requestBody?: never;
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"databases.list": {
		parameters: {
			query: {
				limit?: number;
				cursor?: string;
				teamId: string;
				search?: string;
				engine?: "postgres" | "mysql" | "valkey" | "libsql";
				status?: "provisioning" | "active" | "deleting" | "failed" | "sleeping";
			};
			header?: never;
			path?: never;
			cookie?: never;
		};
		requestBody?: never;
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"databases.create": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		requestBody: {
			content: {
				"application/json": {
					teamId: string;
					name: string;
					/** @enum {string} */
					engine: "postgres" | "mysql" | "valkey" | "libsql";
					version: string;
					regionId: string;
					size:
						| (
								| "nano"
								| "micro"
								| "small"
								| "medium"
								| "large"
								| "xlarge"
								| "2xlarge"
						  )
						| {
								vcpu: number;
								memory_mb: number;
						  };
					storageMb: number;
				};
			};
		};
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"databases.get": {
		parameters: {
			query: {
				teamId: string;
			};
			header?: never;
			path: {
				databaseId: string;
			};
			cookie?: never;
		};
		requestBody?: never;
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"organizations.list": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		requestBody?: never;
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"regions.list": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		requestBody?: never;
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"variables.list": {
		parameters: {
			query?: {
				limit?: number;
				cursor?: string;
				search?: string;
			};
			header?: never;
			path?: never;
			cookie?: never;
		};
		requestBody?: never;
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"variables.set": {
		parameters: {
			query?: never;
			header?: never;
			path?: never;
			cookie?: never;
		};
		requestBody: {
			content: {
				"application/json": {
					key: string;
					value: string;
					sensitive: boolean;
					previews?: boolean;
					linkByDefault?: boolean;
					linkExisting?: boolean;
					resourceId?: string;
				};
			};
		};
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"variables.listForApplication": {
		parameters: {
			query?: never;
			header?: never;
			path: {
				resourceId: string;
			};
			cookie?: never;
		};
		requestBody?: never;
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
	"variables.update": {
		parameters: {
			query?: never;
			header?: never;
			path: {
				id: string;
			};
			cookie?: never;
		};
		requestBody: {
			content: {
				"application/json": {
					key?: string;
					value?: string;
					sensitive?: boolean;
					previews?: boolean;
					linkByDefault?: boolean;
					linkExisting?: boolean;
				};
			};
		};
		responses: {
			/** @description Success */
			200: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": unknown;
				};
			};
			/** @description Error */
			default: {
				headers: {
					[name: string]: unknown;
				};
				content: {
					"application/json": {
						code: string;
						message: string;
						issues?: unknown[];
					};
				};
			};
		};
	};
}
