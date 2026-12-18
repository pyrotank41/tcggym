import { render, screen } from "@testing-library/react";
import { Markdown } from "./Markdown.tsx";

it("renders headings, paragraphs, lists and bold", () => {
  render(<Markdown source={"# Title\n\nSome **bold** text\ncontinued.\n\n## Part\n\n- one\n- two\n\n1. first\n   wrapped\n2. second\n"} />);
  expect(screen.getByRole("heading", { level: 2, name: "Title" })).toBeInTheDocument();
  expect(screen.getByRole("heading", { level: 3, name: "Part" })).toBeInTheDocument();
  expect(screen.getByText("bold").tagName).toBe("STRONG");
  expect(screen.getByText(/Some/)).toHaveTextContent("Some bold text continued.");
  expect(screen.getAllByRole("list")).toHaveLength(2);
  expect(screen.getAllByRole("listitem").map((l) => l.textContent)).toEqual(["one", "two", "first wrapped", "second"]);
});

it("never turns text into markup", () => {
  const { container } = render(<Markdown source={'<img src=x onerror="alert(1)"> and <script>x</script>\n\n- <b>no</b>'} />);
  expect(container.querySelector("img, script, b")).toBeNull();
  expect(container).toHaveTextContent('<img src=x onerror="alert(1)">');
});
