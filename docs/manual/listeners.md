<!-- page: listeners | Entity Listeners -->
# Entity Listeners

**Shared API contract (Luau type notation):**

```luau
export type EntityListenEvent = "leftClick" | "rightClick" | "middleClick"
    | "scrollUp" | "scrollDown" | "mouseEntered" | "mouseExited"

export type EntityListenInfo = {
    kind: EntityListenEvent,
    type: EntityListenEvent,
    button: "left" | "right" | "middle"?,
    x: number,
    y: number,
    mouseX: number,
    mouseY: number,
    localX: number,
    localY: number,
    local_x: number,
    local_y: number,
    wheelX: number,
    wheelY: number,
    amount: number,
}

export type Connection = {
    Disconnect: (self: Connection) -> boolean,
    disconnect: (self: Connection) -> boolean,
    IsConnected: (self: Connection) -> boolean,
    isConnected: (self: Connection) -> boolean,
}
```

::: tabs
== Luau
```luau
local connection = button:Listen("leftClick", function(entity, event)
    print(event.localX, event.localY)
end)
connection:Disconnect()
```

== Python
```python
import math
import neolove as neo
from neolove import *

def onEvent1(entity, event):
    print(event.localX, event.localY)
connection = button.Listen("leftClick", onEvent1)
connection.Disconnect()
```

== C#
```csharp
dynamic connection = button.Listen("leftClick", (Action<dynamic, dynamic>)((entity, @event) => {
    print(@event.localX, @event.localY);
}));
connection.Disconnect();
```

== JavaScript
```javascript
let connection = button.Listen("leftClick", (entity, event) => {
    print(event.localX, event.localY);
});
connection.Disconnect();
```

== TypeScript
```typescript
let connection = button.Listen("leftClick", (entity: any, event: any) => {
    print(event.localX, event.localY);
});
connection.Disconnect();
```
:::

Click events fire on the relevant press inside transformed bounds. Enter/exit
track hover transitions. Scroll events target entities under the pointer.
`x/y` and `mouseX/mouseY` are world cursor coordinates; local aliases are
entity-local; wheel fields are signed raw deltas. `amount` is positive only for
the matching scroll direction and zero for all other events. `button` is `nil`
for hover/scroll.

Disconnect is idempotent and returns whether it removed a live registration.
Deleting an entity recursively disconnects its registrations.

| Connection method | Parameters | Returns | Behavior and edge cases |
| --- | --- | --- | --- |
| `connection:Disconnect()` (`disconnect` alias) | None. | `true` if a live registration was removed; otherwise `false`. | Idempotent. A callback may disconnect itself safely; it will not run on later events. Deleting its entity has the same terminal effect. |
| `connection:IsConnected()` (`isConnected` alias) | None. | `boolean`. | Reports whether the registration is currently eligible for future events. It becomes false immediately after disconnection/entity deletion, including while another callback is being dispatched. |
