local servers = ...

-- A template creates a fresh provider client. The game can keep one lobby
-- interface while choosing a different provider or configuration at startup.
function servers.template(factory)
    assert(type(factory) == "function", "servers.template expects a client factory")
    return { create = factory }
end

function servers.use(template, options)
    assert(type(template) == "table" and type(template.create) == "function",
        "servers.use expects a server template")
    assert(options == nil or type(options) == "table", "server template options must be a table")
    local client = template.create(if options then table.clone(options) else {})
    assert(type(client) == "table", "server template must return a client")
    assert(type(client.host) == "function" and type(client.join) == "function"
        and type(client.listRooms) == "function",
        "server template clients must implement host, join, and listRooms")
    return client
end
