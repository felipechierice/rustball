### 1. **EntityManager Centralizado** (Alta Prioridade)
Criar um módulo dedicado para gerenciamento de entidades que garanta IDs únicos:

```rust
pub struct EntityManager {
    next_id: u32,
    entities: Vec<Entity>,
}

impl EntityManager {
    pub fn spawn(&mut self, builder: EntityBuilder) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let entity = builder.with_id(id).build();
        self.entities.push(entity);
        id
    }
}
```

### 2. **Separar Entity ID de Controller ID** (Alta Prioridade)
Atualmente há confusão entre:
- `entity.id` - identificador único da entidade
- `entity.controller_id` - índice do jogador que controla

Sugestão: Usar tipos distintos para maior clareza:
```rust
pub struct EntityId(pub u32);
pub struct ControllerId(pub usize);
```

### 3. **Validação de IDs Únicos em Debug** (Média Prioridade)
Adicionar uma verificação em `#[cfg(debug_assertions)]` que detecte IDs duplicados:
```rust
fn validate_unique_ids(entities: &[Entity]) {
    let mut seen = HashSet::new();
    for e in entities {
        assert!(seen.insert(e.id), "Duplicate entity ID: {}", e.id);
    }
}
```

### 4. **Lookup por Controller mais Eficiente** (Média Prioridade)
Em vez de iterar todas as entidades para encontrar um jogador, manter um mapa:
```rust
controller_to_entity: HashMap<ControllerId, EntityId>
```

### 5. **Builder Pattern para Entidades** (Baixa Prioridade)
Facilita criar entidades sem erros:
```rust
Entity::builder()
    .position(x, y)
    .radius(15.0)
    .controller(player_index)  // Automaticamente gera ID único
    .build(&mut entity_manager)
```
