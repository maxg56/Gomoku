NAME = Gomoku
TARGET_DIR = $(or $(CARGO_TARGET_DIR),target)

SRCS = $(shell find src -name '*.rs') Cargo.toml $(wildcard Cargo.lock)

all: $(NAME)

# Rebuild whenever a source file or the manifest changes; nothing is
# rebuilt or relinked when everything is up to date.
$(NAME): $(SRCS)
	cargo build --release
	cp $(TARGET_DIR)/release/$(NAME) .

clean:
	cargo clean

fclean: clean
	rm -f $(NAME)

re: fclean all

.PHONY: all clean fclean re
